# M4-P02a – Unabhängige Abnahmetests: eigene KI-Prompts, Kern (INTEG-162, -163, -164, -166, -172, -173)

Zweig `paket/p02a-tests`, Stand mit `int/1222` vom 23.12.2026. Grundlage nur die Spec (04 und 08). Die Testdateien und Berichte des
Bauers wurden nicht gelesen. Der Produktcode wurde für die Schnittstellen gelesen, dabei auch drei kurze Modultests am Ende von
`crates/os-app/src/commands/ai_prompts.rs`; keine Erwartung stammt daraus.

81 Tests, alle `// acceptance: independent`: 73 grün, 8 rot. Alle roten zeigen Abweichungen von der Spec.

| Datei | Inhalt | grün/rot |
|---|---|---|
| `os-model/tests/acceptance_p02a_prompts.rs` | Profil: 100/101, Namen, Kategorien, Rundreise, gleiche Kennung, Platzhalter, HTML-Warnung, Standardgrenze | 9/0 |
| `os-ai/tests/acceptance_p02a_input.rs` | Was hinausgeht: Felder, Platzhalter in Seitentext, Schwärzung vor Kürzung, Emoji, leere Eingaben, Debug | 13/1 |
| `os-ai/tests/acceptance_p02a_run.rs` | Request, Einwilligung, Richtlinie, Budget, Voranschlag, Wiederholung, Pause/Stopp/Abbruch, Änderungen, Protokoll | 28/6 |
| `os-ai/tests/acceptance_p02a_embed.rs` | Embeddings (Bündel, Index, Dimension, Kontextlimit) und Moderation | 11/0 |
| `os-ai/tests/acceptance_p02a_queue.rs` | Warteschlange während des Crawls | 5/1 |
| `os-engine/tests/acceptance_p02a_pages.rs` | Seitentext, HTML, Extraktion, Rendering-Modus | 3/0 |
| `os-app/tests/acceptance_p02a_app.rs` | Echter Crawl: während = danach, stummer Anbieter, 5.000 Zeichen, 101. Prompt | 4/0 |

`os-model`, `os-engine` und `os-app` liefen auf dem Mac mini vor dem Einmischen von `int/1222`, `os-ai` danach.

## Befunde

| Nr. | Spec | Befund | Test |
|---|---|---|---|
| 1 | AI-013, Nachtrag K4-60 | Nach erreichtem Budget, nach überschrittener Reservierung und bei Budget 0 erhalten auch kostenlose Einträge (Moderation, Ollama) und Cache-Treffer `Budget exceeded` | `free_prompts_continue_when_the_budget_is_reached`, `with_budget_zero_only_free_prompts_run`, `an_answer_above_its_reservation_stops_paid_requests`, `cache_hits_are_served_after_the_budget_is_reached` |
| 2 | AI-012 | Die Bestätigungsschwelle zählt während des Crawls je Teil-Lauf: 12 von 12 Requests ohne Bestätigung, obwohl die Schwelle bei den Kosten von drei Seiten lag | `the_threshold_counts_the_whole_crawl_not_each_page` |
| 3 | AI-014 | Wiederholt der Anbieter die Eingabe in seiner Fehlermeldung (400, 401, 403), steht der vollständige Seitentext in `ai_requests` | `the_log_holds_no_content_and_no_file_holds_the_key` |
| 4 | INTEG-161 (15), Klarstellung 23.12.2026 | Der Voranschlag nennt bei unbekanntem Endpunkt `Price unknown` statt `Missing API key` | `an_unknown_endpoint_is_a_missing_key` |
| 5 | AI-026, Klarstellung 14 | `provider::Input` zeigt den Seitentext in der Debug-Ausgabe (Behebung mit `paket/bild`) | `debug_of_the_provider_input_shows_no_content` |

Vor dem Einmischen von `int/1222` rot, danach grün: doppelter `index` in einer Embedding-Antwort (INTEG-161 (16)).

## Lücken der Spec und Hinweise

- INTEG-172: „je Inhaltswert“ ist bei `URL Details` mit mehreren Feldern offen. Der Code kürzt die zusammengesetzten Zeilen, nicht jedes Feld.
- INTEG-164: Platzhalter im System-Prompt sind nicht geregelt. Seiteninhalt kommt dort nicht an (AI-070, geprüft).
- INTEG-164: `{{extraction:<unbekannt>}}` im Prompt-Text wird am Feld `input` markiert, nicht am Feld `prompt`. Die Spec nennt kein Feld.
- AI-020/AI-014: `Error: <Code> <Meldung>` und „keine Seiteninhalte im Protokoll“ widersprechen sich, wenn die Meldung die Eingabe wiederholt; eine Höchstlänge für die Meldung fehlt.
- AI-015: Ob gleiche Eingaben, die gleichzeitig unterwegs sind, nur einmal gesendet werden, ist nicht geregelt. Nicht geprüft.
- AI-008/AI-012: Gebündelt wird je Block von 64 Seiten. Fallen darin Seiten weg, entstehen mehr Requests als nötig, und der Voranschlag vor und nach „Pending (confirmation)“ kann um einen Request abweichen (3 statt 2 bei 127 Texten). Die Kosten sind gleich.

## Nicht geprüft

- Hinweistext „Endpunkt <kennung> ist auf diesem Rechner nicht eingerichtet“: Der Voranschlag hat dafür kein Feld.
- Absturzbericht und Logdateien der App; geprüft sind Crawl-Datei, App-Ordner, Diagnosemeldungen und Debug-Ausgaben.
- Gemini und OpenRouter im Lauf; hartes Beenden per SIGKILL; Rendering mit echtem Browser (fester Test-Renderer).
- Zeitmessung des Crawls: geprüft ist, dass ein Crawl bei stummem Anbieter vollständig endet.
- Bilder, Segmente, INTEG-174, -177 (systemweit) und -190.
