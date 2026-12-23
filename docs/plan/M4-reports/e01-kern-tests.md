# E01 – Unabhängige Abnahmetests: Rechenkern für semantisch ähnliche Seiten (INTEG-180 bis INTEG-184, INTEG-188)

Zweig `paket/e01-kern-tests` ab `dbb9e542`. Grundlage ist `docs/spec/04-custom-integrations.md`; Tests, Fixtures und Berichte des
Bauers wurden nicht gelesen. Gelesen wurden `os_store::ai::embeddings` sowie aus `os_analyze::semantic` die Dateien `mod.rs`,
`vectors.rs` und `rules.rs` vollständig (also auch nicht öffentliche Teile) und das Ende von `relevance.rs`; `similarity.rs` und
`ann.rs` nicht.

Dateien: `crates/os-analyze/tests/acceptance_e01_semantic.rs` (36 Tests), `acceptance_e01_ann.rs` (5 Tests, 3 Benchmarks),
`acceptance_e01_support/mod.rs` (Vergleichsrechnung in f64, Zufall mit festem Seed), `crates/os-store/tests/acceptance_e01_embeddings.rs`
(5 Tests).

## Ergebnis des ersten Laufs

Linux (GitHub-Lauf 51112536270, Stand `06db4e57`): 41 grün, 2 rot. Die Benchmarks liefen im Release-Profil auf dem Mac mini.

| Kriterium | Test | Stand |
|---|---|---|
| Schwelle „≥“: genau darauf, 0,000002 und 0,0001 darunter, 0,000002 darüber; vier Schwellen, 2 bis 1.536 Dimensionen | `a_pair_exactly_on_the_threshold_counts_and_just_below_does_not` | grün |
| Laufschuh-Seiten, Schwellenwechsel ohne neues Laden, Wertebereich der Schwellen | `running_shoe_pages_…`, `a_changed_threshold_…`, `thresholds_outside_…` | grün |
| Gleichstand → kleinste Adresse; auch bei anderer Additionsreihenfolge; kleiner Vorsprung ist kein Gleichstand | `ties_choose_…`, `permuted_vectors_…`, `a_small_lead_…` | grün |
| Zufällige Mengen gegen die eigene Rechnung über alle Paare | `random_sites_match_the_pairwise_reference` | grün |
| Identische Vektoren = 1, extreme Beträge, einzelne Seite, nur anderes Fragment | `identical_directions_…`, `extreme_magnitudes_…`, `a_single_page_…`, `addresses_differing_…` | grün |
| Schwerpunkt aus normalisierten Vektoren, Low Relevance genau auf der Schwelle, Schwerpunkt ohne Richtung | `the_centroid_…`, `the_off_topic_…`, `a_relevance_score_…`, `a_centroid_without_direction_…` (danach verschärft) | grün |
| URL ohne Vektor, Nullvektor, NaN, unendlich, veralteter Text, Teilfunktionen einzeln | `a_url_without_…`, `unusable_vectors_…` (beide Crates), `a_vector_of_a_changed_text_…`, `both_parts_…` | grün |
| Detailansicht (INTEG-183) | `the_detail_list_…` (2) | grün |
| Regeln, Vorrang, gleiche Regel, Paarregeln, Kombination, nicht indexierbar, ungültige Muster (INTEG-184) | 6 Tests im Abschnitt „Regeln“ | grün |
| Mehrere Sätze, nie zwischen Modellen vergleichen (INTEG-188) | `switching_the_set_…`, `vectors_of_different_models_…`, `several_sets_…` | grün |
| **Modellwechsel beim mitgelieferten Prompt und zurück** (INTEG-180, Nachtrag 22.12.2026) | `changing_the_model_keeps_the_vectors_of_the_earlier_model`, `switching_the_model_back_shows_the_earlier_scores` | **rot** |
| Wiederholung, Threadzahl, Reihenfolge, erneutes Öffnen | `repeated_runs_…`, `results_survive_…`, `vectors_are_bit_identical_…`, `a_new_vector_replaces_…` | grün |
| Grenze 50.000, Näherung = exakt bei 10 Seiten, Trefferquote, Regeln und wahre Werte in der Näherung | 5 Tests in `acceptance_e01_ann.rs` | grün |

| Benchmark (Mac mini, Release, ein Lauf) | Grenze der Spec | gemessen |
|---|---|---|
| 10.000 URLs, 768 Dimensionen, exakt, mit Laden | ≤ 60 s | 0,95 s |
| 60.000 URLs, 256 Dimensionen: nächster Partner / Paare | ≥ 99 % / ≥ 990 | 59.998 von 60.000 / 1.000 von 1.000 (30 s) |
| 150.000 URLs, 256 Dimensionen: nächster Partner / Paare | keine eigene Grenze | 149.222 von 150.000 (99,48 %) / 991 von 1.000 (109 s) |

## Befund (mit Schema 12 behoben)

`ai_embeddings` hat den Primärschlüssel `(url_id, prompt_id, prompt_version)`, `put` ersetzt vorhandene Zeilen. Ein Modellwechsel unter
`system:page-embedding` Version 1 löscht so die Vektoren des früheren Modells. INTEG-180 verlangt nach dem Rückwechsel „Werte des
früheren Satzes, 0 Requests“. Der Orchestrator hat den Befund bestätigt; behoben ist er durch R0a (Schema 12).

## Nachtrag nach dem Lauf: Lücken geschlossen (INTEG-181, Nachtrag 22.12.2026, in `int/1222`)

Zweiter Lauf auf Linux (51159799531, Stand `0933b847` mit Schema 12): **44 grün, 2 rot**.

- Grün geworden: beide Tests zum Modellwechsel; der Befund unten ist mit Schema 12 behoben.
- Rot wie erwartet: `fragment_variants_count_as_one_partner_of_a_third_page` (2 statt 1 Partner; Punkt 1).
- Rot, **neuer Befund**: `values_within_the_rounding_margin_are_a_tie`. Zwei Partner liegen 0,0000001 auseinander, also im
  Spielraum von Punkt 2; genannt wird trotzdem die größere Adresse. Der Spielraum gilt im Code bisher nur für die Schwellen.
- Clippy brach an einem Übersetzungsfehler außerhalb dieses Pakets ab (`acceptance_ev02_client.rs`, Feld `website_id` fehlt). Für die
  Dateien dieses Pakets gab es keine Meldung, ein vollständiger Clippy-Lauf steht aber noch aus.

| Punkt | Abgleich mit den Tests |
|---|---|
| 1 Fragmente | neu: `fragment_variants_count_as_one_partner_of_a_third_page`; erwartet **rot**, Behebung im Paket E01-Anbindung |
| 2 Rechenspielraum | neu: `values_within_the_rounding_margin_are_a_tie`, `values_within_the_rounding_margin_reach_the_threshold`. Die alten Tests liegen mit 0,000002 außerhalb des Spielraums und passen. Die Sortierprüfung in `the_detail_list_matches_…` lässt jetzt denselben Spielraum zu, weil Gleichstände nach Adresse stehen |
| 3 Negative Werte | bisher ungeprüft; jetzt in `a_centroid_without_direction_yields_no_score` (Partner mit −1) |
| 4 Reihenfolge | `ties_choose_the_smallest_address` passt unverändert |
| 5 Schwerpunkt ohne Richtung | Test ließ bisher auch einen Wert zu; jetzt verschärft: leer und nicht „Low Relevance“ |
| 6 Veraltete Vektoren, andere Sätze | `a_vector_of_a_changed_text_…`, `vectors_of_different_models_…` passen unverändert |
| 7 Näherung | Datensatz mit 256 Dimensionen und festem Seed passt |

## Dritter Lauf: Festlegung vom 23.12.2026, mit `paket/e01-anbindung` (`3e26cceba`)

Mac mini, Stand `760c8e46d`: **46 grün, 0 rot**; Clippy für `os-store` und `os-analyze` (alle Ziele) ohne Meldung. Die Tests zu
Fragmenten und Gleichständen sind damit grün. Angepasst: Grenze 100.000 und Budget 32.768; in den großen Näherungsläufen wird der
nächste Partner nur noch gemeldet, verlangt werden 99 % der Paare, von beiden Seiten aus.

| Benchmark (Release, ein Lauf, 256 Dimensionen) | Paare | nächster Partner | Zeit |
|---|---|---|---|
| 60.000 exakt | 1.000 von 1.000 | 59.998 von 60.000 | 16 s |
| 60.000 genähert (erzwungen) | 1.000 von 1.000 | 59.995 von 60.000 | 20 s |
| 150.000 genähert | **990 von 1.000, genau die Grenze** | 148.717 von 150.000 (99,1 %) | 59 s |

Bei 150.000 Seiten gibt es keinen Abstand zur Grenze; bei mehr Seiten kann die Quote darunter fallen. Nicht gemessen.
10.000 URLs mit 768 Dimensionen exakt: 0,97 s.

## Erwartungen und Kenntnis des Codes

Vor dem Lesen des Codes wurde **keine Erwartung schriftlich festgelegt**: Spec und Code wurden kurz hintereinander gelesen, alle Tests
entstanden danach. Die Tests sind deshalb nicht streng blind.

- Schon durch Auftrag und Akzeptanzkriterien vorgegeben: die Schwerpunkte (Schwellen, Gleichstände, Nullvektor, NaN, Modelle, veraltete
  Vektoren, Regeln, Indexierbarkeit, Schwerpunkt, Wiederholung, Näherung, erneutes Öffnen), die Beispielwerte, die Regelbeispiele und
  die Trefferquote. Die Zahlen kommen aus der eigenen Rechnung.
- Vom Code beeinflusst: Der Abstand 0,000002 für „knapp darunter“ wurde in Kenntnis des Spielraums 2,5e-7 gewählt. Die Reihenfolge bei
  gleichem Wert und der Umgang mit veralteten Vektoren folgten der Schnittstellenbeschreibung. Die Fälle Fragment, Schwerpunkt ohne
  Richtung und extreme Beträge wurden auch wegen des gelesenen Codes geprüft.
- Bei den Fragmenten war das Verhalten gegenüber einer dritten Seite aus dem Code bekannt und wurde als Lücke gemeldet, nicht getestet.

## Nicht geprüft

- Embedding-Prompt, Anbieterlauf, Anbindung an die Analyse, Tabs, Exporte, INTEG-185, INTEG-186, INTEG-189 (noch nicht gebaut).
- Ablehnung ungültiger Muster beim Speichern der Konfiguration: geprüft ist nur das Übersetzen der Regeln im Kern.
- Textvergleich der Detailansicht, Anzeige mit drei Nachkommastellen, tatsächliche Auslastung aller Kerne, Abbruch.
- Die in der Spec genannten Fixture-Dateien: Die Daten entstehen im Test.
