# M4-D06 Fragen-Oberfläche (Etappe a) – unabhängige Abnahme

Testagent, Zweig `ai/d06-tests` (abgezweigt von `ai/d06` @ 13191ee8; nach dem K4-98-Commit des Bauers `4c780b22` (+ `71b99f38`)
wurde `ai/d06` eingemergt, geprüft ist dieser Stand). Soll ausschließlich aus `docs/spec/08-ai.md` AI-030/AI-031 mit allen
Nachträgen (K4-45, Bildfragen 28.11., Segment-Bereich aus AI-020 28.11., K4-63, K4-94/K4-95, K4-92, K4-98), `docs/spec/05-ui.md`
UI-004 (Schalter, K4-89) und UI-125 (Nachtrag 29.11.) sowie den Kriterien (1)–(8) aus `docs/plan/M4-packages.json` (M4-D06,
`prompt_notes`). Bericht und Tests des Bauers wurden nicht gelesen; Produktcode nur für Command-Namen, Antwortformen und Test-IDs.

## Urteil

**Abgenommen mit Befund.** 42 von 43 eigenen Tests grün (Rust 26/27, Vitest 14/14, Playwright 2/2 in chromium und webkit).
Ein Befund (B-1): „Ersetzen“ beim Import umgeht die Namensregel unter aktiven Fragen. K4-98 ist auf allen drei Ebenen erfüllt
(Command, Crawl mit automatischer Ausführung gegen den ai-mock, Weg über Konfigurationsdialog → Bibliothek → „OK“ im echten Kern).

## Tests

| Datei | Ebene | Tests |
|---|---|---|
| `crates/os-app/tests/acceptance_d06_commands.rs` | Commands gegen den echten Kern, ohne Crawl | 23 |
| `crates/os-app/tests/acceptance_d06_crawl.rs` | Commands + Crawl der Fixture-Site (\|G\| = 25) gegen den ai-mock (`acceptance_d05_support`) | 4 |
| `apps/desktop/src/features/ai/questions/acceptance-d06.test.tsx` | Vitest, Dialog/Editor mit MockCore-Antworten | 14 |
| `apps/desktop/e2e/acceptance/d06-questions.spec.ts` | Playwright gegen os-app-bridge (freshState), chromium + webkit | 2 |

Eigene Fixtures: `tests/fixtures/ai/questions-ui-acceptance/` (Zweck je Datei im Kopf von `acceptance_d06_commands.rs`); dazu die
Fixtures des Pakets aus `tests/fixtures/ai/questions-ui/`.

## Kriterium → Test → Ergebnis

| Kriterium (Spec) | Test(s) | Ergebnis |
|---|---|---|
| (1) AI-030: ungültige Frage (`id` mit Großbuchstaben, `predicate` mit `choices`, doppeltes Feld K4-92, kaputtes JSON) → Fehler mit Feldangabe, nichts gespeichert, auch bei Live-Prüfung (`dryRun`) | `invalid_question_reports_field_and_saves_nothing`; Vitest „Kriterium (1)“ | ok |
| (1) AI-030: doppelter `name` unter aktiven Fragen (auch ggü. aktiver Systemfrage) → Fehler an `name` | `duplicate_name_among_active_questions_is_a_save_error_at_name`, `same_name_allowed_while_inactive_but_activation_reports_name`; Vitest „Kriterium (4): abgelehntes Aktivieren“ | ok |
| (1) AI-030: Namensregel auf jedem Speicherweg (Import „Ersetzen“) | `import_replace_does_not_create_duplicate_active_names` | **rot → B-1** |
| AI-030 Live-Validierung: gültige Frage mit `dryRun` schreibt nichts | `live_check_of_valid_question_writes_nothing` | ok |
| AI-031 Versionsregel beim Speichern (1.2.0 → 1.3.0) | `saving_changed_instructions_raises_minor_version` | ok |
| (2) AI-031: Export → Import identisch (bytegenau nach Löschen + Wiederimport; Export in Datei = Text; Import aus Datei) | `export_import_round_trip_is_identical`, `export_import_of_system_question_is_identical` | ok |
| (2) AI-031: gleiche `id`, andere Definition → Rückfrage ohne Schreiben; „als Kopie“ → `-copy`, erneut `-copy-2`; „Ersetzen“ → 1.3.0 | `import_conflict_asks_and_copy_or_replace_resolve_it`; Vitest „Kriterium (2)“, „Konflikt mit einer Systemfrage“ | ok |
| Import kaputt/fremde Form (abgeschnitten, Profilausschnitt, Liste, leer, `null`, je mit/ohne `choice`) → nichts angelegt | `import_of_broken_or_foreign_json_adds_nothing` | ok |
| (3) AI-031: Systemfragen schreibgeschützt auf jedem schreibenden Command (Speichern neu/als Bearbeitung, `dryRun`, Löschen, Import „Ersetzen“) | `system_questions_are_read_only_on_every_writing_command`; Vitest „Kriterium (3)“ (kein Löschen in der Systemzeile) | ok |
| (3) AI-031: „Bearbeiten“ → `<id>-custom`, „<Name> (custom)“, keine zweite Kopie, Kopie änderbar, Systemfrage unverändert | `edit_of_system_question_creates_custom_copy`; Vitest „Kriterium (3)“ | ok |
| AI-031 „Kopieren“: neue `id`, gleiche Definition, nicht aktiv | `copy_creates_user_question_with_new_id_and_same_definition` | ok |
| (4) erste Hälfte + K4-63: Aktivieren schreibt nur die `id` nach `ai.active_questions`, keine Definition | `activate_system_question_writes_only_id_and_enables_ai`; Vitest „Kriterium (4), erste Hälfte“ | ok |
| Aktivieren: keine Dubletten; Deaktivieren entfernt auch vorhandene Dubletten | `activation_is_idempotent_and_deactivation_removes_every_copy_of_the_id` | ok |
| Aktivieren unbekannte `id` / Bildfrage im Profil / doppelter Name → nichts geschrieben (auch `ai.enabled` nicht) | `failed_activation_changes_neither_active_questions_nor_enabled` | ok |
| K4-98 Kriterium 1 (Command): `ai.enabled = false` → Aktivieren `page-type` → `["page-type"]`, `enabled = true` | `activate_system_question_writes_only_id_and_enables_ai`, `activate_user_question_enables_ai_too` | ok |
| K4-98 Kriterium 1 (Crawl): anschließender Crawl mit automatischer Ausführung → Einträge für `page-type`, Requests an `/v1/decisions` | `activating_in_the_dialog_enables_ai_and_the_next_crawl_runs_the_question` (Vergleich: `same_profile_set_directly_runs_the_question_during_the_crawl`) | ok (mit JSON-LD-Extraktion, s. U-3) |
| K4-98 Kriterium 2: Deaktivieren → leer, `ai.enabled` bleibt `true` | dieselben Tests; Playwright Test 2 | ok |
| K4-98: Profil mit aktiven Fragen und `ai.enabled = false` auf anderem Weg → keine Ausführung | `active_questions_with_ai_disabled_from_elsewhere_do_not_run` | ok |
| K4-98 über den Nutzerweg: Bibliothek → Schließen → „OK“ im Konfigurationsdialog verliert `ai.enabled` und die Aktivierung nicht | Playwright Test 1 (chromium, webkit) | ok |
| (5) AI-031 Versionsvergleich: geänderte Felder; gespeicherte Version in der Crawl-Datei gegen aktuelle; Kopie in `ai_questions` unverändert | `diff_shows_changed_fields`, `diff_between_stored_and_current_version_shows_changed_fields`; Vitest „Kriterium (5)“ | ok |
| (6) AI-030 Nachtrag 28.11. (a): Bildfrage bei Import (auch mit `choice`) und Speichern → Fehler an `subject`, Hinweis de/en, Bibliothek unverändert | `image_question_import_and_save_are_rejected_at_subject`; Vitest „Kriterium (6)“ | ok |
| (7) AI-020 Nachtrag 28.11.: Segment-Hinweis in der Zeile (de/en, nicht bei Fragen ohne Segment) und am Feld „Geltungsbereich“ des Editors (de/en, live) | Vitest „Kriterium (7)“ ×2; Rust `list_shows_…` (Segment in der Zeile) | ok |
| (8) / UI-004 K4-89: Schalter aus → jeder `ai.questions*`-Command (auch `dryRun`) mit demselben Fehler wie `ai.decisionsRun`, nichts geschrieben, keine Exportdatei; Abdeckung aller registrierten Fragen-Commands | `switch_off_every_question_command_fails_like_other_ai_commands_and_writes_nothing` | ok |
| (8) Schalter aus → kein Abschnitt, kein Dialog, kein Command; Ausschalten bei offenem Dialog blendet ihn aus | Vitest „Schalter … aus“ | ok |
| K4-63/K4-95: Hinweis „Profileintrag nicht verwendet“ an der Frage (abweichender und identischer Eintrag), Wortlaut de/en; ohne aktive Systemfrage kein Hinweis; nur an `page-type` | `shadowed_profile_entry_notice_at_the_question` | ok |
| AI-031 Liste: Reiter System/Benutzer, Herkunft, Version der Bibliotheksdatei, aktiv | `list_shows_system_and_user_questions_with_origin_version_and_active` | ok |
| Löschen einer eigenen aktiven Frage → auch aus `ai.active_questions`; unbekannte `id` ändert nichts | `deleting_active_own_question_also_deactivates_it` | ok (Auslegung, U-1) |
| UI-125: Schließen direkt nach „aktiv“ wartet auf die Bestätigung; ohne Bestätigung spätestens nach 3 s zu | Vitest „Schließen“ ×2 | ok |
| de/en vollständig (Katalog, im Code verwendete Schlüssel) | Vitest „de/en“ | ok |

## Befunde

**B-1 – „Ersetzen“ beim Import erzeugt zwei aktive Fragen mit gleichem Namen.** Test
`acceptance_d06_commands.rs::import_replace_does_not_create_duplicate_active_names` (rot).
- Spec: AI-030 „`name` ist 1–60 Zeichen lang und eindeutig unter allen aktiven Fragen (sonst Speicherfehler mit Feldangabe)“;
  Kriterium (1) des Pakets nennt den doppelten `name` ausdrücklich.
- Ablauf: Profil mit aktiver Benutzerfrage `alpha` („Alpha Check“) und aktiver Systemfrage `page-type` („AI Page Type“); Import von
  `alpha-system-name.question.json` (gleiche `id`, Name „AI Page Type“) → Rückfrage; Antwort `choice: "replace"`.
- Erwartet: Fehler mit Feldangabe `name`, Profil unverändert.
- Tatsächlich: `{"state":"replaced","id":"alpha","errors":[]}`; danach sind „AI Page Type“ zweimal unter den aktiven Fragen. Der
  Editor-Weg (`ai.questionsSave`) prüft die Regel (`duplicate_name_…` grün), der Import-Weg nicht.
- Hinweis aus dem Code (nicht als Soll verwendet): `import()` in `crates/os-app/src/commands/ai_questions.rs` ruft nach
  `resolve(…, Replace)` nicht `active_errors` auf; dasselbe gilt sinngemäß für „als Kopie“ nicht (die Kopie ist inaktiv).

## Unklarheiten

- **U-1 Löschen einer aktiven Benutzerfrage.** Die Spec sagt nicht, was mit `ai.active_questions` geschieht. Geprüft als Auslegung:
  die `id` verschwindet auch dort (eine verwaiste `id` wäre im nächsten Lauf ein Fehler „Frage nicht im Profil“). Grün.
- **U-2 „Abbrechen“ im Konfigurationsdialog nach Änderungen im Bibliotheksdialog.** Der Dialog schreibt sofort; ob „Abbrechen“ des
  umgebenden Konfigurationsdialogs diese Änderungen zurücknehmen soll, regelt weder AI-031 noch UI-125. Nicht geprüft (nur „OK“).
- **U-3 K4-98, zweiter Teil des Kriteriums 1, hängt an K4-73.** Mit dem Standardprofil (ohne JSON-LD-Extraktion) bekommt `page-type`
  auf der Fixture-Site 22 × `Skipped (input unavailable)` und 3 × `Skipped (scope)`, also Einträge, aber keinen Request – gleich ob
  über den Dialog oder direkt im Profil aktiviert (Vergleichstest). Das Kriterium verlangt „Mock-Log enthält Requests an
  `/v1/decisions`“, nennt aber keine Extraktionseinstellung. Geprüft mit `extraction.structured_data.json_ld = true` (wie D01b).
  Kein D06-Befund; für den Planer: Kriterium um die Voraussetzung ergänzen oder K4-73 entscheiden.
- **U-4 „Kopieren“ (nicht Import).** Die Spec legt Suffixe nur für „Bearbeiten“ (`-custom`) und „als Kopie speichern“ beim Import
  (`-copy`) fest. Geprüft nur: neue `id`, keine Systemkennung, gleiche Definition, nicht aktiv.

## Gegenprobe

Lauf 1, kurzzeitiger lokaler Patch auf dem Mini (nicht committet, danach zurückkopiert und `touch`):
1. `preview_required` in `ai_questions.rs` immer `Ok` (`if true {`) → `switch_off_every_question_command_…` **rot**
   (`ai.questionsList null: Schalter aus darf nicht gelingen`).
2. K4-98 entfernt (`let enable = false && …`) → `activate_system_question_writes_only_id_and_enables_ai` **rot**
   (`K4-98: … "enabled":false`) und `activate_user_question_enables_ai_too` **rot**.

Ergebnis: `test result: FAILED. 0 passed; 3 failed; … 20 filtered out`. Zusätzlich zeigt B-1 selbst, dass die Namensprüfung rot werden kann.

## Läufe (Mini, `wt/fix-ai-preview-stale`, unter `heavy.lock`, Logs `/Volumes/osbuild/openspider/ai-d06-tests-*`)

| Lauf | Zeit (Sperre) | Inhalt | Ergebnis |
|---|---|---|---|
| 1 | 01.12. 01:35:24–01:38:44 (3 min 20 s) | fmt, Commands, Crawl, clippy, typecheck, Vitest, Bridge-Build, Playwright, Gegenprobe | fmt 1 (eigene Dateien, formatiert); Commands 22/23 (B-1); Crawl 2/3 (Test-Fixture, U-3); clippy 0; tsc 0; Vitest 13/14 (eigener Testfehler: Editor offen beim Reiterwechsel, behoben); Playwright 4/4; Gegenprobe 3/3 rot |
| 2 | 03:40:38–03:42:00 (1 min 22 s) | fmt, Crawl (+ Vergleichstest, Diagnose), Commands, clippy, typecheck, Vitest | fmt 0; Crawl 2/4 (beide `page-type`-Crawls `Skipped (input unavailable)` → U-3); Commands 22/23 (B-1); clippy 0; tsc 0; Vitest 14/14 |
| 3 | 03:59:31–03:59:48 (17 s) | Crawl mit JSON-LD, clippy | Crawl 4/4; clippy 0 |

Sperrzeit gesamt rund 5 min; Wartezeit auf die Sperre rund 2 h bzw. 2 h 05 min. Die Commit-Bedingung (K4-98-Commit auf `ai/d06`)
war nach 90 min (22:25) noch nicht erfüllt; der Lauf des Bauers wartete bis dahin auf demselben Baum an der Sperre, deshalb habe ich
weiter gewartet. Der Commit kam um 23:31, danach lief kein Lauf des Bauers mehr. Endstand: `cargo fmt --all --check` 0,
`cargo clippy -p os-app --all-targets --locked -- -D warnings` 0, `npm run -w apps/desktop typecheck` 0.

## Nicht geprüft

- Kriterium (4), zweite Hälfte (Tab „AI Decisions“ erscheint/verschwindet) und Etappe b (Formular, Dropdown „Ausführung“ AI-035,
  Kästchen „Pflichtfeld“): laut Auftrag nicht Teil dieser Abnahme.
- Nur lesend geöffnete Sitzung bzw. fremder Writer: Die Spec sagt zum Bibliotheksdialog nichts (Kern: `config.set` antwortet mit
  `err-db-read-only`).
- Warnung „Segment entspricht keinem Segment des Profils“ beim Speichern: steht nur im Planhinweis (`prompt_notes`, Nachtrag 28.11.,
  Punkt 2), nicht in der Spec.
- Hinweis aus den `notices` von `ai.decisionsRun` an der Frage im Dialog (K4-95 „an der Frage“): geprüft ist die Liste
  (`ai.questionsList`), nicht die Übernahme der `notices` eines gelaufenen KI-Laufs.
- axe (critical/serious): prüft der Bauer laut Plan; hier nicht wiederholt.
