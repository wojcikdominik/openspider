# E01 – Unabhängige Abnahmetests: Rechenkern für semantisch ähnliche Seiten (INTEG-180 bis INTEG-184, INTEG-188)

Zweig `paket/e01-kern-tests` ab `dbb9e542`. Grundlage ist `docs/spec/04-custom-integrations.md`; Tests, Fixtures und Berichte des
Bauers wurden nicht gelesen. Gelesen wurden `os_store::ai::embeddings` sowie aus `os_analyze::semantic` die Dateien `mod.rs`,
`vectors.rs` und `rules.rs` vollständig (also auch nicht öffentliche Teile) und das Ende von `relevance.rs`; `similarity.rs` und
`ann.rs` nicht.

Dateien: `crates/os-analyze/tests/acceptance_e01_semantic.rs` (33 Tests), `acceptance_e01_ann.rs` (5 Tests, 3 Benchmarks),
`acceptance_e01_support/mod.rs` (Vergleichsrechnung in f64, Zufall mit festem Seed), `crates/os-store/tests/acceptance_e01_embeddings.rs`
(5 Tests).

## Ergebnis

Linux (GitHub-Lauf 51112536270, Stand `06db4e57`): 41 grün, 2 rot. Die Benchmarks liefen im Release-Profil auf dem Mac mini.

| Kriterium | Test | Stand |
|---|---|---|
| Schwelle „≥“: genau darauf, 0,000002 und 0,0001 darunter, 0,000002 darüber; vier Schwellen, 2 bis 1.536 Dimensionen | `a_pair_exactly_on_the_threshold_counts_and_just_below_does_not` | grün |
| Laufschuh-Seiten, Schwellenwechsel ohne neues Laden, Wertebereich der Schwellen | `running_shoe_pages_…`, `a_changed_threshold_…`, `thresholds_outside_…` | grün |
| Gleichstand → kleinste Adresse; auch bei anderer Additionsreihenfolge; kleiner Vorsprung ist kein Gleichstand | `ties_choose_…`, `permuted_vectors_…`, `a_small_lead_…` | grün |
| Zufällige Mengen gegen die eigene Rechnung über alle Paare | `random_sites_match_the_pairwise_reference` | grün |
| Identische Vektoren = 1, extreme Beträge, einzelne Seite, nur anderes Fragment | `identical_directions_…`, `extreme_magnitudes_…`, `a_single_page_…`, `addresses_differing_…` | grün |
| Schwerpunkt aus normalisierten Vektoren, Low Relevance genau auf der Schwelle, Schwerpunkt ohne Richtung | `the_centroid_…`, `the_off_topic_…`, `a_relevance_score_…`, `a_centroid_without_direction_…` | grün |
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

## Befund

`ai_embeddings` hat den Primärschlüssel `(url_id, prompt_id, prompt_version)`, `put` ersetzt vorhandene Zeilen. Ein Modellwechsel unter
`system:page-embedding` Version 1 löscht so die Vektoren des früheren Modells. INTEG-180 verlangt nach dem Rückwechsel „Werte des
früheren Satzes, 0 Requests“. Der Orchestrator hat den Befund bestätigt; behoben wird er in R0a. Bis dahin bleiben beide Tests rot.

## Lücken der Spec

1. Zählen zwei Adressen, die sich nur im Fragment unterscheiden, bei einer dritten Seite als ein oder zwei Partner? Der Code zählt
   beide (gelesen, nicht getestet); im Normalfall entfernt die Normalisierung Fragmente vorher.
2. Schwerpunkt ohne Richtung (Vektoren heben sich auf): kein Verhalten festgelegt. Geprüft ist nur, dass kein ungültiger Wert entsteht.
3. INTEG-181 nennt den Bereich 0–1, der Kosinus kann negativ sein. Offen ist, was bei einem negativen nächsten Partner erscheint.
4. Rechenspielraum: Die Spec nennt nur 0,9500 und 0,9499. Der Kern lässt 0,00000025 Spielraum; ab wann zwei fast gleiche Werte als
   Gleichstand gelten, ist nicht festgelegt.
5. INTEG-183: Reihenfolge bei gleichem Wert fehlt. Der Test erwartet die Adresse, wie die Schnittstelle sie dokumentiert.
6. `embed-bench-60k`: Dimension und Aufbau der Gruppen fehlen, deshalb ein eigener Datensatz mit 256 Dimensionen.
7. Veraltete Vektoren: Dass ein Vektor zu geändertem Text aus der Rechnung fällt, steht nur mittelbar in INTEG-180 (Hash des Texts).

## Nicht geprüft

- Embedding-Prompt, Anbieterlauf, Anbindung an die Analyse, Tabs, Exporte, INTEG-185, INTEG-186, INTEG-189 (noch nicht gebaut).
- Ablehnung ungültiger Muster beim Speichern der Konfiguration: geprüft ist nur das Übersetzen der Regeln im Kern.
- Textvergleich der Detailansicht, Anzeige mit drei Nachkommastellen, tatsächliche Auslastung aller Kerne, Abbruch.
- Die in der Spec genannten Fixture-Dateien: Die Daten entstehen im Test.
