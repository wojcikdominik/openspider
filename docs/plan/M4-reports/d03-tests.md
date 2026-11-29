# M4-D03 (1.1-Etappe) – unabhängige Abnahmetests

Testagent, Zweig `ai/d03-tests` ab dem Bau-Stand `c7ab40fd`. Erwartungen nur aus `docs/spec/08-ai.md` (Abschnitt C,
Konventionen, AI-030 bis AI-037 samt Nachträgen 26.–28.11.2026) und 04 INTEG-168/INTEG-173. Nicht gelesen: Bericht
`d03.md`, `questions_library.rs`, die Commit-Texte von `ai/d03` und die Golden-CSVs.

Gegenstand: AI-050, AI-051, AI-053, AI-054, AI-055. AI-052, AI-056, AI-057, AI-058 (1.2) sind nicht geprüft.

## Testdateien

| Datei | Inhalt |
|---|---|
| `crates/os-ai/tests/acceptance_d03_library.rs` | 13 Tests: die Fragendateien gegen JSON-Schema, Format, Spec-Vorgaben und das Ersatzweg-Schema |
| `crates/os-app/tests/acceptance_d03_run.rs` | 12 Tests: Crawl der Fixture-Site, danach „KI-Analyse starten“ (`ai.decisionsRun`) gegen den ai-mock, Auswertung von `ai_answers`, `ai_questions` und dem Mock-Log |
| `tests/fixtures/ai/d03-acceptance/site/scenario.toml` | eigene Grenzfall-Site: Seite ohne Title, ohne Meta Description, mit zwei Titles, mit zwei Meta Descriptions, mit JSON-LD `Product` und `BreadcrumbList` |

Die Bibliotheksfragen kommen unverändert aus `resources/ai/questions/library/` in das Profil (`ai.questions`). In 1.1
gibt es dafür keinen anderen Weg: Die App lädt die Systembibliothek nicht, und CLI oder IPC kennen keinen Befehl
„Bibliotheksfrage aktivieren“. Die Hilfen kommen aus `acceptance_d05_support` (App, Mock, Fixture-Site); das Modul
selbst ist unverändert.

## Spec-Kriterium → Test → Ergebnis

| Spec | Kriterium | Test | Ergebnis |
|---|---|---|---|
| AI-030 | Jede mitgelieferte Frage validiert gegen das Schema (JSON-Schema und Formatregeln), Dateiname `<id>.question.json` | `every_library_file_validates_against_the_question_schema` | grün |
| AI-030 (N01 E17) | Keine Bildfrage in der 1.1-Bibliothek | `the_1_1_library_contains_no_image_question` | grün |
| AI-050…055 | `id`, `name` wie in der Spec, `name` eindeutig, `version` SemVer | `the_five_questions_exist_with_spec_ids_and_names` | grün |
| AI-050…055 | `instructions` englisch, 1–2.000 Zeichen | `instructions_are_english_and_within_limits` | grün |
| AI-050 | Genau 14 Werte in Spec-Reihenfolge, Typ `choice` | `page_type_has_exactly_the_14_values_in_order` | grün |
| AI-050 | Eingaben, `page_text` max. 3.000, Geltungsbereich S, Standard-Schwellwerte | `page_type_inputs_scope_and_thresholds` | grün |
| AI-050 | Mock-Werte auf der Fixture: 1 × homepage, 3 × category, 5 × product, 1 × contact, 1 × legal, 1 × search-results; Summe der Wert-Filter = 22 | `page_type_values_and_scope_on_the_fixture_site` | grün (mit JSON-LD-Extraktion, siehe U1) |
| AI-050 | noindex, 404, 301 → `Skipped (scope)`, 0 Requests für diese URLs | dto. | grün |
| AI-050 | `structured_data_types` als kommagetrennte Liste (`Product, BreadcrumbList`) | `page_type_sends_structured_data_types_as_comma_separated_list` | grün |
| AI-050 / AI-032 K4-26 | Standardprofil ohne Extraktion → 22 × `Skipped (input unavailable)`, kein Request | `page_type_without_structured_data_extraction_follows_k4_26` | grün (Spec-Lage, siehe U1) |
| AI-051 | Genau 5 Werte in Reihenfolge; die ersten vier = Wortliste INTEG-168 | `search_intent_has_5_values_first_four_match_integ_168` | grün |
| AI-051 | Konsistenz gegen `prompt-library.json` | `search_intent_matches_prompt_library_when_present` | grün, aber leer: Datei fehlt (INTEG-168 ist 1.2) |
| AI-051 | Eingaben, `page_text` max. 2.000, S, Standard-Schwellwerte | `search_intent_inputs_scope_and_thresholds` | grün |
| AI-051 | Produkte `transactional`, Ratgeber `informational`, Kontakt `navigational`; Seite mit Confidence 0,41 liegt unter `low_confidence_below` 0,6 | `search_intent_values_and_low_confidence_on_the_fixture_site` | grün |
| AI-053 | `predicate`, Eingaben, max. 3.000, Geltungsbereich HTML-200 auch nicht indexierbar | `soft_404_is_a_predicate_with_scope_including_non_indexable` | grün |
| AI-053 | Soft-404- und Platzhalterseite `true`, ausverkauftes Produkt `false`, Zähler True = 2; 404/301 `Skipped (scope)`; noindex gefragt; 23 Requests | `soft_404_true_for_soft_404_and_placeholder_23_requests` | grün |
| AI-054 | `predicate`, Eingaben `title`, `h1`, `page_text` (3.000), S | `title_matches_content_definition` | grün |
| AI-054 | Unpassender Title → `false` (0,08), alle anderen 21 `true` | `title_matches_content_false_only_for_the_wrong_title_page` | grün |
| AI-054 | Seite ohne Title → `Skipped (empty input)`, kein Request | `title_matches_content_skips_page_without_title` | **rot** (B1) |
| AI-054 | Mehrere Titles → `Title 1` | `title_matches_content_uses_title_1` | grün |
| AI-055 | `predicate`, Eingaben `meta_description`, `title`, `h1`, `page_text` (3.000), S | `meta_description_matches_content_definition` | grün |
| AI-055 | Unpassende Meta Description → `false` | `meta_description_matches_content_false_for_the_wrong_description_page` | grün |
| AI-055 | Seite ohne Meta Description → `Skipped (empty input)` | `meta_description_skips_page_without_description` | **rot** (B1) |
| AI-055 | Mehrere Meta Descriptions → `Meta Description 1` | `meta_description_uses_description_1` | grün |
| AI-034 | Ersatzweg-Schema je Bibliotheksfrage strikt, `abstain` Pflicht, eine Property je `value` | `fallback_schema_of_each_library_question_is_strict_with_abstain` | grün |
| AI-031 / AI-039 | Alle fünf aktiv: je 25 Einträge, im Geltungsbereich 22 + 22 + 23 + 22 + 22 = 111, alle beantwortet; `ai_questions` mit genau einer Version je Frage und der Definition der Datei; nur Statuswerte aus AI-020 | `all_five_library_questions_together` | grün |

Summe: 25 Tests, 23 grün, 2 rot.

## Befunde

**B1 (mittel) – Seite ohne Title bzw. ohne Meta Description wird gefragt statt übersprungen.**
Spec: 08 AI-054, Kriterium „Seite ohne Title → `Skipped (empty input)` (kein Request)“; AI-055, „Seite ohne Meta
Description → `Skipped (empty input)`“.
Beobachtet: Auf der Grenzfall-Site sind `/no-title` (H1 und Text vorhanden, kein `<title>`) und `/no-description`
(Title, H1 und Text vorhanden, keine Meta Description) beide `Success`, und für jede ging genau ein Decisions-Request
raus. Der Request für `/no-title` trägt keinen Title, die Fixture stimmt also.
Erwartet: `Skipped (empty input)`, 0 Requests.
Ursache von außen: Die Engine überspringt nur, wenn *alle* gewählten Felder leer sind (AI-032, INTEG-173). Die
Fragendateien bilden „Title bzw. Meta Description ist Pflichteingabe“ nicht ab, und das Format hat dafür kein Feld.
Folge: Für Seiten ohne Title bzw. ohne Meta Description entstehen Kosten und Antworten ohne Aussagekraft. Bei AI-055
liegt die Seite ohne Meta Description dann vermutlich als `false` im späteren Issue, obwohl die Spec sie ausnimmt.
Lösung entweder im Format bzw. in der Engine (eine Pflichteingabe je Frage) oder als Spec-Klärung (siehe U2).

**B2 (niedrig, nur Hinweis an D02a) – Reihenfolge in `answer_json`.**
Bei Produktseiten steht `product` als erster Eintrag der gespeicherten `probabilities` von `page-type`, also in der
Reihenfolge der Mock-Antwort und nicht in der Reihenfolge der Definition. Nach AI-033 („übernimmt … unverändert“) ist das
zulässig. AI-036 verlangt die Definitionsreihenfolge erst für die Spalte `<Q> Probabilities`, und die baut D02a. Der
Test prüft deshalb nur die Wertemenge. D02a muss beim Bilden der Spalte nach der Definition sortieren.

## Spec-Unklarheiten

- **U1 – Seitentyp im Standardprofil:** AI-050 nimmt `structured_data_types` als Eingabe. Nach AI-032 (Nachtrag K4-26)
  ist das Feld ohne Extraktion strukturierter Daten „nicht vorhanden“ (Standard: aus), und Fragen, die es brauchen,
  erhalten `Skipped (input unavailable)`. Beobachtet (Test grün): Im Standardprofil bekommt die Bibliotheksfrage
  Seitentyp auf allen 22 Seiten `Skipped (input unavailable)`, und es geht kein Request raus. Das Kriterium „Summe der
  Wert-Filterzähler = 22“ nennt keine Extraktion; erfüllt ist es nur mit JSON-LD an. Zu klären: Soll ein fehlendes
  `structured_data_types` bei einer Frage mit weiteren Eingaben als leer gelten statt als „nicht vorhanden“? Oder soll
  die Bibliotheksfrage das Feld nicht verlangen? Oder gehört „Extraktion an“ in die Testfixture von AI-050?
- **U2 – „leere Eingabe“ bei AI-054/AI-055 und AI-032:** AI-032 und INTEG-173 überspringen nur, wenn *alle* gewählten
  Felder leer sind. AI-054 und AI-055 verlangen das Überspringen schon, wenn Title bzw. Meta Description fehlt, obwohl
  H1 und Text vorhanden sind. AI-032 nennt als Beispiel sogar „Title-Frage auf Seite ohne Title“. Die Spec sagt nicht,
  wie eine Frage ihr Schlüsselfeld als Pflicht kennzeichnet (B1).
- **U3 – Pfad der Bibliothek:** 08 Abschnitt C nennt `resources/ai/questions/<id>.question.json`, gebaut und im Plan
  (M4 `owns`) ist es `resources/ai/questions/library/`. Bei Schema- und Fixture-Pfaden steht in der Spec ein Nachtrag
  „Pfad an den Bau angepasst“, hier fehlt er. Geprüft wurde der gebaute Ordner.
- **U4 – Konsistenztest AI-051 gegen `prompt-library.json`:** Die Datei gehört zu INTEG-168 (Paket P03, 1.2) und
  liegt in 1.1 nicht vor. Geprüft wurde gegen die Wortliste in 04 INTEG-168. Der Dateitest läuft leer, bis die Datei
  existiert.
- **U5 – „Ratgeber“ in AI-051:** Gezählt sind die drei Ratgeber-Artikel. Ob der Gesundheitsratgeber (eigene Gruppe
  der Fixture-Tabelle) auch `informational` sein muss, sagt die Spec nicht; er ist nicht geprüft.

## Nicht geprüft und warum

- **Filter als Produktfunktion** (AI-037: `<Q>: <value>`, `AI Search Intent: Low Confidence`, `AI Soft 404: True`):
  `decisions::results` ist ein Stub von D02. Die Filterzähler sind im Test nach der Definition aus AI-037 aus
  `ai_answers` gezählt, die echte Filterfunktion nicht.
- **Issues** (AI-053 `Soft 404 / Placeholder (AI)`, AI-054 `Title Not Matching Content (AI)`, AI-055 `Meta Description
  Not Matching Content (AI)`): AI-041 ist nach Plan M4 kein 1.1-Inhalt, `decisions::issues` ist ein Stub von D04.
- **AI-053 Filter `AI Soft 404: Disagrees With Heuristic`:** Die Phrasenerkennung aus ONPAGE-147 ist im Baum nicht
  gebaut (kein Code mit Soft-404-Heuristik), der Filter auch nicht (D02). Es gibt keine Schnittstelle, gegen die man
  testen könnte. Ob das Kriterium für 1.1 gilt, sollte der Orchestrator festlegen.
- **Golden-Zähler** `tests/golden/ai/page-type.csv` und `search-intent.csv`: Die Rolle erlaubt sie nicht als Quelle.
  Geprüft sind nur die Zähler, die die Spec selbst nennt.
- **Seitentypen der übrigen zehn S-Seiten** (Ratgeber, Gesundheit, Soft-404, Platzhalter usw.): Die Spec legt sie
  nicht fest („u. a.“); geprüft ist nur, dass sie einen der 14 Werte haben.
- **Englische `instructions`:** nur eine Heuristik (keine deutschen Sonderzeichen oder Funktionswörter, englische
  Funktionswörter vorhanden). Ob die Kriterien „beobachtbar“ sind, ist inhaltlich nicht maschinell geprüft.
- **CLI-Weg:** nicht eigens geprüft. Fragen kommen dort ebenfalls über das Profil an (`--config`, AI-030, Nachtrag
  28.11.2026 (b)); geprüft ist der Profilweg über IPC.

## Läufe (Mac mini, Bau-Baum `/Volumes/osbuild/openspider/wt/ai-d03`, unter `heavy.lock`)

| Lauf | Befehle | Ergebnis | Log |
|---|---|---|---|
| 1 | `cargo test -p os-ai --locked --test acceptance_d03_library`, `cargo test -p os-app --locked --test acceptance_d03_run` | os-ai kompilierte nicht (falsche `jsonschema`-API im Test); os-app 7 grün / 3 rot (davon 1 Testfehler: Reihenfolge in `answer_json`, siehe B2) | `/Volumes/osbuild/openspider/ai-d03-tests-run1.log` |
| 2 | wie 1, dazu `cargo clippy -p os-ai -p os-app --all-targets --locked -- -D warnings` | os-ai 13/13 grün (0,02 s); os-app 10 grün / 2 rot (2,73 s); clippy grün | `/Volumes/osbuild/openspider/ai-d03-tests-run2.log` |

`cargo fmt --all --check` grün (auf dem Mini, ohne Sperre). Freier Platz zu Beginn 223 GB. Die Linker-Warnung
`__eh_frame section too large` beim Binden von os-app-Tests kommt von der Umgebung, nicht von diesen Dateien.

**Ergebnis: ABNAHME MIT BEFUNDEN** (B1 rot in zwei Tests; U1 und U2 brauchen eine Entscheidung).
