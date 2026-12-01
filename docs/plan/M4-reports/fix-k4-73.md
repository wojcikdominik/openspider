# Fix `fix-k4-73` – nicht erhobene Opt-in-Felder werden weggelassen (K4-73, Variante (b))

Zweig `fix/k4-73`, Basis `origin/main` `9d006193` plus Spec-Commit `6faf9de2`. Spec: 08 AI-032 [M4], Nachtrag
01.12.2026 (K4-73), dazu Nachtrag K4-24/K4-26 (Quelle der Eingabefelder), K4-62 (Pflichtfelder, AI-030), AI-050,
AI-012. Kein Referenzprodukt angesehen.

## Ursache und Stelle

Die Entscheidung „Eingabe nicht verfügbar“ fällt an genau einer Stelle: `os_ai::run::items::input_unavailable`
(`crates/os-ai/src/run/items.rs`). Für `structured_data_types` galt dort `page.structured_data_types.is_none()` →
`Skipped (input unavailable)`. Die Engine setzt das Feld nur, wenn die Extraktion strukturierter Daten im Crawl an war
(`os-engine/src/ai_input.rs`, `sd_enabled.then(...)`, gespeichert als NULL bzw. JSON-Liste); im Standardprofil ist es
`None`. Damit erhielt die Seitentyp-Frage (AI-050, Eingaben `url`, `title`, `h1`, `h2`, `structured_data_types`,
`page_text`) auf allen 22 Seiten von S `Skipped (input unavailable)`.

Aufrufer derselben Funktion:

- Warteschlange während des Crawls: `run/queue.rs` → `items::mark_unavailable` je Seitenblock; am geordneten Ende
  `items::mark_open` → `mark_unavailable`.
- Lauf nach dem Crawl: `run/job.rs::run_decisions` → `items::mark_unavailable` (ohne Segment) und
  `mark_unavailable_in_segments` (Fragen mit Segment-Bereich).
- Voranschlag: `run/job.rs::estimate_decisions` → bisher nur `mark_unavailable_in_segments` (über
  `prepare_segments`), **nicht** `items::mark_unavailable`. Der Schätzer der App (`os-app/src/commands/ai_run.rs`,
  `estimate`) übernimmt die Entscheidung aus dem Kern (`os_ai::run::estimate_decisions`); dort war keine Änderung nötig.

Das leere Feld selbst lässt die Eingabeaufbereitung schon heute weg (`decisions/input/mod.rs::build_values`: leere
Liste → kein Wert; alle Felder leer → `Skipped (empty input)`; Pflichtfeld leer → `Skipped (empty input)`, K4-62).
`run_item` übergibt `None` als leere Liste.

## Änderung

1. `crates/os-ai/src/run/items.rs` (Commit `ai:`): neue private Funktion `structured_data_types_unavailable`, von
   `input_unavailable` für `structured_data_types` verwendet:

   ```rust
   page.structured_data_types.is_none()
       && (question.is_required(InputField::StructuredDataTypes) || !page.has_page_inputs())
   ```

   - nicht verpflichtend, Extraktion war aus → nicht „nicht verfügbar“; die Aufbereitung lässt das Feld weg, die
     Frage läuft mit den übrigen Feldern bzw. `Skipped (empty input)`, wenn alle leer sind;
   - Pflichtfeld (`required`, K4-62) und `None` → weiter `Skipped (input unavailable)`;
   - `page_text`, `h2`, `html_lang`, `image_context` unverändert (Punkt 3 von K4-24).
2. `crates/os-ai/src/run/job.rs::estimate_decisions` (Commit `ai:`, drei Zeilen inkl. Kommentar): ruft wie der Lauf
   `items::mark_unavailable` vor der Planung. Ohne diese Zeile schreibt die Planung des Voranschlags für einen Eintrag
   ohne vorhandene Zeile (z. B. Frage nach dem Crawl aktiviert) bei einem Pflichtfeld `Skipped (empty input)`; der Lauf
   überschreibt nur offene Einträge und behielte diesen Status – Kriterium 3 wäre dann verletzt und Voranschlag und Lauf
   schrieben verschiedene Status. Der Test `required_structured_data_types_stays_input_unavailable` prüft genau diese
   Reihenfolge (Voranschlag, dann Lauf).

Keine Manifeständerung, keine neue Abhängigkeit, kein Eingriff in `decisions/exec/mod.rs`, `run/control.rs` oder
`os-app/src/commands/ai_run.rs`.

## Kriterium → Test → Ergebnis

| Kriterium (AI-032, Nachtrag 01.12.2026) | Test | Ergebnis |
|---|---|---|
| 1 Standardprofil, `page-type` aktiv → 22 Ergebnisse, 22 Requests, kein `Skipped (input unavailable)`, kein `structured_data_types` im gesendeten Inhalt, Voranschlag 22 ausführbar | `os-app` `fix_k4_73_app::standard_profile_page_type_estimate_and_run_cover_22_pages` (Crawl der Fixture-Site, `ai.costEstimate`, `ai.decisionsRun`) | ok (Lauf 1) |
| 1 (Warteschlange während des Crawls) | `os-app` `fix_k4_73_app::standard_profile_page_type_runs_during_the_crawl`; `os-ai` `fix_k4_73::page_type_runs_in_the_queue_during_the_crawl_without_extraction` | ok (Lauf 1) |
| 1 (Kern, Voranschlag = Lauf) | `os-ai` `fix_k4_73::page_type_runs_without_structured_data_types_when_extraction_was_off` | ok (Lauf 1) |
| 2 Mit Extraktion → `structured_data_types` wie bisher gesendet | `os-app` `fix_k4_73_app::with_extraction_page_type_sends_structured_data_types` (Seite `/fields`, JSON-LD); `os-ai` `fix_k4_73::page_type_with_extraction_sends_structured_data_types` | ok (Lauf 1) |
| 3 Pflichtfeld im Standardprofil → `Skipped (input unavailable)` für alle Einträge, kein Request | `os-ai` `fix_k4_73::required_structured_data_types_stays_input_unavailable` (Voranschlag vor dem Lauf) | ok (Lauf 1) |
| 4 Einziges Feld → `Skipped (empty input)` | `os-ai` `fix_k4_73::only_structured_data_types_is_empty_input_without_extraction` | ok (Lauf 1) |
| gemeinsame Entscheidung (Quelle × Pflichtfeld) | `os-ai` `fix_k4_73::shared_decision_follows_k4_73` | ok (Lauf 1) |

Alle Tests tragen `// spec: AI-032 [M4]`, die Seitentyp-Tests zusätzlich `// spec: AI-050 [M4]`.

## Umgestellte Bestandstests (freigegeben im Auftrag, Punkt 3)

| Test | altes Soll | neues Soll |
|---|---|---|
| `os-app/tests/acceptance_d03_run.rs`: `page_type_without_structured_data_extraction_follows_k4_26` → **`page_type_without_structured_data_extraction_runs_without_the_field_k4_73`** | 22 × `Skipped (input unavailable)`, 3 × `Skipped (scope)`, 0 Requests | 22 × `Success`, 0 × `Skipped (input unavailable)`, 3 × `Skipped (scope)`, 22 Requests ohne Zeile „Structured Data Types“ |
| `os-app/tests/acceptance_d05_app.rs`: `k_structured_data_types_are_null_without_extraction` → **`k_structured_data_types_are_null_without_extraction_and_omitted_k4_73`** (Kriterium aus K4-26) | Frage (`url`, `structured_data_types`) ohne Extraktion: 22 × `Skipped (input unavailable)`, 0 Requests | 22 × `Success`, 0 × `Skipped (input unavailable)`, 22 Requests ohne Zeile „Structured Data Types“; der Teil „NULL ohne Extraktion / Liste mit Extraktion“ unverändert |

Beide Kommentare verweisen auf K4-73 und nennen das alte Soll.

Nicht umgestellt, weil weiter grün und nicht im Widerspruch: `os-ai/tests/run_job.rs::missing_inputs_are_skipped_and_title_questions_run`
(Seiten mit `InputSource::Unavailable`, dort bleibt es nach der engsten Lesart bei `Skipped (input unavailable)`, siehe
offene Frage 1). `os-app/tests/acceptance_d01b_run.rs::invalid_profile_entry_with_system_id_does_not_break_the_run`
enthält einen jetzt veralteten Kommentar („erhält page-type nach K4-26 `Skipped (input unavailable)`“); die Prüfungen
hängen nicht davon ab, der Test ist fremd und bleibt unverändert.

## Befunde

### Cache

Der Cache-Schlüssel einer Frage (`decisions/exec/mod.rs::cache_key`) besteht aus Aufgabe, `id`, Version, Parametern,
Weg, Anbieter, Modell, Endpunkt, Reasoning-Stufe und dem Hash der **gesendeten** Eingabe (`input_hash` über
`PreparedInput`). Die Fragendefinition ändert sich nicht. Bisher übersprungene Einträge hatten keinen Request und
damit keinen Cache-Eintrag; jetzt entsteht ein Eintrag mit dem Hash der Eingabe ohne das Feld. Dieser Hash ist
identisch mit dem einer Seite mit eingeschalteter Extraktion und leerer Liste (Feld ebenfalls weggelassen) – richtig,
weil der gesendete Inhalt identisch ist. Einträge mit Typen sind unverändert. Keine Kollision, keine Ungültigkeit
bestehender Cache-Einträge.

**Bestehende Crawl-Dateien:** Einträge, die vor diesem Fix `Skipped (input unavailable)` erhalten haben, bleiben so:
`mark_unavailable` schreibt nur über offene Einträge, und `Selection::Open` wählt `Skipped (…)` nicht. Erst ein Lauf
über alle Einträge (`Selection::All`, falls die Oberfläche ihn anbietet) oder ein neuer Crawl liefert Ergebnisse. Für
1.1 betrifft das nur Crawl-Dateien aus Vorabständen (1.1 ist nicht veröffentlicht); gemeldet, nicht umgebaut.

### Oberfläche

Der Hinweis „Für diese Frage fehlen gespeicherte Seiteninhalte – Seiten erneut crawlen“ hängt am Status, nicht an der
Frage (`apps/desktop/src/i18n/canon/i18n/{de,en}.ftl` `status-hint-input-unavailable`,
`apps/desktop/src/features/ai/run/i18n/{de,en}.ftl` `ai-run-input-unavailable`). Einen eigenen Text für die
Seitentyp-Frage oder für `structured_data_types` gibt es nicht (gesucht in `apps/desktop/src`). Nach dem Fix erscheint
der Hinweis bei der Seitentyp-Frage im Standardprofil nicht mehr. Verbleibender Fall: eigene Frage mit
`structured_data_types` als **Pflichtfeld** ohne Extraktion – dort ist der Hinweis „Seiten erneut crawlen“ irreführend,
weil ein erneuter Crawl nur mit eingeschalteter Extraktion hilft. Außerhalb meiner Dateien; nur gemeldet.

## Offene Fragen

1. **Woran „Extraktion war aus“ erkannt wird (engste Lesart gebaut).** `PageAiFields.structured_data_types = None`
   bedeutet laut Typ-Dokumentation „Extraktion war aus“, die Engine setzt es aber auch für Seiten ohne gespeicherte bzw.
   ableitbare Eingaben (`InputSource::Unavailable`, Punkt 3 von K4-24) auf `None` – unabhängig von der Einstellung.
   Gebaut: weggelassen wird nur bei Quelle `Parsed`/`Stored`/`Derived` (dort ist `None` eindeutig „aus“); bei
   `Unavailable` bleibt es bei `Skipped (input unavailable)`. Abweichung von (b) nur in diesem Randfall: Crawl ohne
   gespeicherte KI-Eingaben **und** ohne gespeichertes HTML, Extraktion aus, Frage mit `structured_data_types` ohne
   `page_text`/`h2`/`html_lang` (z. B. `title` + `structured_data_types`). Für die Seitentyp-Frage ohne Belang (sie
   braucht `page_text`). Exakt ließe es sich über die Crawl-Konfiguration (`extraction.structured_data`) im Kern
   entscheiden; das ändert die Signatur von `input_unavailable`/`mark_unavailable` (Aufrufer in `job.rs`, `queue.rs`)
   oder `PageAiFields` (os-model) – bitte entscheiden.
2. **Spec-Kriterium K4-26 nicht angepasst.** Das Akzeptanzkriterium „(K4-26) Crawl mit ausgeschalteter Extraktion … eine
   Frage mit diesem Feld erhält nach dem Crawl `Skipped (input unavailable)`“ steht unverändert in AI-032; der Nachtrag
   K4-73 ersetzt nur den Teilsatz der Beschreibung. Der Test dazu ist umgestellt (siehe oben); die Kriterienzeile sollte
   im Spec nachgezogen werden (Spec-Datei nicht in meinen Pfaden).
3. **Bestehende Einträge `Skipped (input unavailable)`** in Crawl-Dateien aus Vorabständen (siehe Cache): keine
   Nachbehandlung gebaut.

## Fremde Dateien (K2-92)

| Datei | Änderung | Begründung |
|---|---|---|
| `crates/os-ai/src/run/job.rs` | `estimate_decisions`: eine Zeile `items::mark_unavailable(conn, &questions, &job.pages)?;` plus Kommentar | AI-012 (Voranschlag = Lauf), Kriterium 3 von K4-73; im Auftrag erlaubt (`run/**` soweit nötig), schmal gehalten wegen paralleler Änderungen an `job.rs` |
| `crates/os-app/tests/acceptance_d03_run.rs` | ein Test umgestellt | Freigabe im Auftrag, Punkt 3 |
| `crates/os-app/tests/acceptance_d05_app.rs` | ein Test umgestellt | Freigabe im Auftrag, Punkt 3 |

## Läufe

Ein Lauf auf dem Mac mini (`/Volumes/osbuild/openspider/wt/fix-k4-73`, `CARGO_TARGET_DIR=target-shared`, unter
`heavy.lock`), Skript `/Volumes/osbuild/openspider/fix-k4-73-run1.sh`, Log `/Volumes/osbuild/openspider/fix-k4-73-run1.log`
(Stand Commit `15d1c62c`; der Bericht kam danach, ohne Codeänderung). Gestartet 08:52, Sperre 10:00:28.

| Schritt | Ergebnis | Ende |
|---|---|---|
| `cargo fmt --all --check` | Exit 0 | 10:00:33 |
| `cargo clippy -p os-ai -p os-app --all-targets --locked -- -D warnings` | Exit 0 | 10:02:15 |
| `cargo test -p os-ai --locked --no-fail-fast` (vollständig, inkl. `fix_k4_73`: 6 Tests) | Exit 0, kein Fehlschlag | 10:07:45 |
| `cargo test -p os-app --locked --no-fail-fast --test fix_k4_73_app --test acceptance_d03_run --test acceptance_d05_app --test acceptance_d05_quit --test acceptance_d01b_run --test ai_run_app --test ai_run_crawl --test ai_run_quit --test ai_run_segments --test ai_run_session --test ai_cost_budget --test ai_cost_consent --test ai_cost_settings --test ai_cost_warning_n01 --test acceptance_u01_consent --test acceptance_u01_cost --test acceptance_u01_settings` (inkl. `fix_k4_73_app`: 3 Tests) | Exit 0, kein Fehlschlag | 10:13:20 |

Kein fremder Test rot. Die Warnung `linker_messages` erscheint bei allen os-app-Testprogrammen (Linker, nicht aus
diesem Paket). Volles Gate nicht gelaufen (CI auf dem Integrationszweig).
