# S3 – Abweisungszähler und Einschränkungen im Manifest (01 CRAWL-154) – Bauerbericht

Stand 14.12.2026, Zweig `paket/s3-abweisungszaehler` (enthält S1a–S1d und S2), Worktree `openspider-wt/s3`.
Grundlage: CRAWL-154, OUT-233/OUT-234 sowie die Berichte S2 (`s2-lesesichten.md`) und S1d (`s1d-fortsetzen.md`).
Neu ist Schema 9 (`0009_restrictions.sql`). `READ_API_VERSION` und `manifest_version` bleiben 1.

**Alle Exit-Codes unten stammen aus dem eigenen Zielverzeichnis `$B/target-s3`** auf dem Build-Rechner.

## Was gebaut ist

1. **Bildung der Werte** (`crates/os-store/src/restrictions.rs`):
   - `compute` liest die Werte aus der Crawl-Datei, `stamp` legt sie in `crawl_meta` ab, `clear` entfernt sie.
   - `on_state` setzt beides an den Zustand:
     - `Running` entfernt die Werte.
     - `Paused`, `Completed` und `Failed` bilden sie neu.
     - `Incomplete` und ein Schema unter 9 lassen sie unverändert.
   - `on_state` hängt an zwei Stellen, jeweils in derselben Transaktion:
     - am Ende von `write_meta` im Writer (`writer.rs`). Dort sind Warteschlange, Seiten, Flags und Zusatzfakten des
       Batches schon geschrieben. Das deckt den Start eines Laufs sowie Ende und Pause durch die Engine ab;
     - in `meta::set_meta` bei `key == "state"`. Das deckt „Stoppen ohne Engine“ ab (`lifecycle::stop_unowned` und
       den Stopp der App), ohne dass Engine oder App geändert werden.
   - `hosts_given_up` wird nie geschrieben und ist deshalb NULL.
   - `discarded_pattern_cap`, `discarded_trap_guard` und `trap_patterns` werden als `0` geschrieben.
2. **Manifest**: Migration `0009_restrictions.sql` legt `q_manifest` neu an.
   - Alle 32 bisherigen Zeilen sind Wort für Wort aus 0008 übernommen; dazu kommen die 17 neuen Schlüssel.
   - Die neuen Schlüssel kommen aus `crawl_meta` über die CTE `rs`. Diese liefert nichts, solange `state = 'Running'`
     ist, die Sicht zeigt dann also NULL.
   - Weitere Änderungen: `SCHEMA_VERSION = 9`, `MANIFEST_KEYS` um die 17 Schlüssel ergänzt, `q_columns` unberührt.
3. **Was die Crawl-Datei zusätzlich festhält** (siehe eigener Abschnitt): drei URL-Flags.
   - `url_limit`: welche URL-Grenze eine abgewiesene URL nicht aufgenommen hat.
   - `body_truncated` und `links_capped`: Spiegel der vorhandenen Zusatzfakten.
   - Neue Spalten oder Tabellen gibt es nicht.
4. **Fixtures** `tests/fixtures/crawl-limits/*`: 14 kleine Szenarien, je Grund eines (siehe Abweichungen).

## Schlüssel → Quelle in der Crawl-Datei → Test

Gezählt werden immer nur interne URLs (`urls.is_internal = 1`). Die Abkürzungen der Testdateien:

- **E** = `crates/os-engine/tests/abweisungszaehler.rs`
- **St** = `crates/os-store/tests/restrictions_manifest.rs`
- **Ü** = `crates/os-export/tests/abweisungszaehler_uebersicht.rs`

| Schlüssel | Quelle | Test |
|---|---|---|
| `queue_remaining` | `queue JOIN urls`, intern (auch zurückgestellte Einträge stehen in `queue`) | E `ending_at_the_url_limit_…`, `a_paused_crawl_carries_…`; St `every_reason_…` |
| `discarded_depth_limit` | `state = 'discovered'`, `not_crawled_reason = 'depth_limit'`; dazu `list_mode_depth` nur mit `crawl_depth >= 2` (eingestellte Listentiefe > 0) | E `the_depth_limit_counts_one_url_…`, `list_mode_with_the_default_depth_0_…`; St |
| `discarded_folder_depth` / `_query_params` / `_url_length` | `discovered` + `url_limit` + Flag `url_limit` = `folder_depth` / `query_params` / `url_length`; Zeilen ohne Flag siehe unten | E `the_folder_depth_…`, `the_query_parameter_…`, `the_url_length_…`; St `url_limit_rows_without_flag_…` |
| `discarded_redirect_limit` | `discovered` + `redirect_limit` | E `the_redirect_limit_counts_…` |
| `discarded_session_guard` | `discovered` + `session_guard` | E `the_session_guard_counts_…` |
| `discarded_pattern_cap`, `discarded_trap_guard` | bis S4 konstant `0` | E `a_crawl_without_any_limit_…`; St |
| `blocked_robots_unreachable` | `state = 'done'`, `status_code = 0`, `no_response_reason = 'blocked_by_robots_unreachable'` | E `an_unreachable_robots_txt_…` |
| `pages_truncated` | Flag `body_truncated` an abgerufener interner HTML-Seite | E `truncated_pages_are_counted`; St |
| `pages_links_capped` | Flag `links_capped` an abgerufener interner Seite | E `pages_with_capped_links_…`; St |
| `hosts_given_up` | nicht geschrieben (CRAWL-149 fehlt) → NULL | alle Erwartungen in E/St |
| `blocked_robots` | `done`, `status_code = 0`, `no_response_reason = 'blocked_by_robots'` (unabhängig von `in_tables`) | E `robots_rules_and_exclusions_…` |
| `blocked_private_target` | `done`, `status_code = 0`, `no_response_reason = 'blocked_private_target'` | E `urls_refused_by_the_target_protection_…` |
| `trap_patterns` | bis S4 konstant `0` | E `a_crawl_without_any_limit_…` |
| `restricted` | `1`, wenn ein „ja“-Wert > 0 ist (`Restrictions::restricted`) | St `only_the_gap_keys_set_restricted`; alle E |

Zwei Regeln gelten für alle `discarded_*`-Zähler:

- **Nur nicht abgerufene URLs**: Eine URL, die später doch eingereiht wird, verliert ihren Grund (`UrlUpdate::State`
  setzt ihn auf NULL). Eine abgerufene URL ist `done`. In beiden Fällen zählt sie nicht mehr.
- **Keine Doppelzählung von Fragmenten**: Eine Fragment-URL ohne eigenen Abruf (Zusatzfakt `crawl.fragment_base`) ist
  dieselbe Adresse wie ihre Basis und zählt nicht ein zweites Mal.

## Akzeptanzkriterium → Test (alle mit `// spec: CRAWL-154`)

| Kriterium | Test |
|---|---|
| Ohne Grenze, Warteschlange leer → alles `0`, `restricted = 0` | E `a_crawl_without_any_limit_has_all_counters_0_and_is_not_restricted`; St `a_crawl_without_any_restriction_…`; `read_api_manifest.rs` (abgeschlossene Datei) |
| Je „ja“-Zeile eine Fixture mit bekannter Zahl; andere `0`; `restricted = 1`; `completeness` nach OUT-233 | E: Tiefe (1), Ordnertiefe (2), Parameter (2), URL-Länge (1), Weiterleitung (1), Sitzungsschutz (2), robots.txt 503 (2), abgeschnitten (1), Linkdeckel (1), Warteschlange (URL-Grenze, Pause). `assert_counters` prüft jedes Mal alle 17 Schlüssel. Musterdeckel und Fallenwächter: Hinweise für S4 |
| Dieselbe URL, von 100 Seiten verlinkt, zählt einmal | E `the_depth_limit_counts_one_url_linked_from_100_pages_once` |
| Erst jenseits der Tiefe, dann über kürzeren Weg abgerufen → zählt nicht | E `a_url_first_beyond_the_depth_limit_and_then_fetched_over_a_shorter_path_does_not_count` (Abweisung belegt durch das Ereignis `skipped_depth_limit = 1`); St `a_rejected_url_fetched_later_or_requeued_…` |
| Externe URLs an einer Grenze ändern keinen Zähler | E Ordnertiefe/Parameter/URL-Länge: die externe URL steht mit `url_limit` in der Datei, die Übersicht zählt sie mit, das Manifest nicht; St (externe Zeilen 3, 16, 20, 23) |
| Listenmodus Tiefe 0 → `discarded_depth_limit = 0`, `restricted = 0` | E `list_mode_with_the_default_depth_0_is_not_restricted` (mit Tiefe 1 zählt `/e1`) |
| `--max-urls`: `limit_reached`, `limited`, `queue_remaining` = wartende interne URLs, `restricted = 1` | E `ending_at_the_url_limit_names_the_waiting_internal_urls` |
| Pause: Stand der Pause, `queue_remaining > 0`; Fortsetzen = Endwerte ohne Pause (ein Thread); zweiter Leser liest während des Laufs NULL | E `a_paused_crawl_carries_the_pause_values_and_resuming_gives_the_uninterrupted_end_values`; St `the_values_are_null_while_running_…` |
| `blocked_robots` = Zahl der Zeilen bei Anzeige an, gleicher Wert bei Anzeige aus; robots.txt-Regel + Ausschluss → `restricted = 0`; 503 → `blocked_robots_unreachable > 0`, `restricted = 1` | E `robots_rules_and_exclusions_keep_urls_out_without_restricting_the_crawl`, `an_unreachable_robots_txt_is_a_technical_gap` |
| `trap_patterns` = `count(DISTINCT pattern) FROM q_trap_evidence WHERE braked = 1` | nicht prüfbar, weil `q_trap_evidence` fehlt (Festlegung: Prüfung durch S4). Bis dahin gesetzt und `0`: E `a_crawl_without_any_limit_…` |
| Migrierte abgeschlossene Datei → alle NULL; pausierter Crawl einer älteren Version, migriert und zu Ende gecrawlt → Werte passen zur Datei | St `migrated_files_of_every_older_schema_have_all_keys_null` (Archiv v1–v8, `schema-v2.ospider`, `schema-v6-html.ospider`); E `a_completed_file_of_an_older_version_has_all_keys_null`, `a_paused_crawl_of_an_older_version_gets_values_matching_the_file_when_it_ends` (`schema-v2.ospider`, fortgesetzt mit `SimFetcher`; Manifest = `restrictions::compute` der Datei) |
| „Durch Limits übersprungen“ unverändert (Golden) | Ü `the_skipped_by_rows_of_the_overview_are_unchanged_for_the_limit_fixtures`, Golden `tests/golden/crawl-limits/overview-skipped.txt` (Werte von Hand aus dem Aufbau der Fixtures abgeleitet, nicht mit `UPDATE_GOLDEN` erzeugt) |

Commits: `60e50b04` (store), `940388de` (engine), `7809e221` (test), dazu der Bericht.

Zusätzlich:

- „Neue Werte bei jedem Zustandswechsel“, Stoppen ohne Engine: St `the_values_are_null_while_running_and_formed_at_pause_and_end`.
- Nachtragen der Flags durch die Migration: St `the_migration_carries_truncation_facts_over_into_flags`.
- Entfernen des Flags beim Neuabruf: St `a_new_fetch_without_truncation_removes_the_flag`.

## Festlegungen (Orchestrator, 14.12.2026)

- Musterdeckel (CRAWL-152) und Fallenwächter (CRAWL-153) kommen mit S4; `q_trap_evidence` gibt es noch nicht.
  - Bis dahin sind `discarded_pattern_cap`, `discarded_trap_guard` und `trap_patterns` bei beendetem oder pausiertem
    Crawl `0` (gesetzt, nicht NULL).
  - S4-Gründe und S4-Sichten werden nicht vorweggenommen. Die Zählung ist so gebaut, dass S4 nur seinen Grund und seine
    Sicht einhängt.
  - Das Kriterium zu `trap_patterns` prüft S4.
- `blocked_private_target` ist ein echter Zähler (OUT-275 ist auf dem Zweig).
- `hosts_given_up` bleibt NULL (CRAWL-149 nicht umgesetzt).
- Eine neue Migration nur bei Bedarf, bestehende Migrationen nie ändern. Sie ist nötig, weil die Sicht in der Datei
  steht. Daraus folgen Schema 9 und alle Folgeänderungen aus den Berichten S2 und S1d.
- Fixture-Dateien werden nur mit den eigenen Mitteln des Repos migriert (Skript `generate.py`, `openspider --load-crawl`
  aus dem Worktree auf dem Build-Rechner).
- Fehlt der Grund je URL in der Datei, wird er möglichst schmal ergänzt. Ergänzt ist genau eine Angabe: das Flag
  `url_limit`. Die beiden anderen Flags spiegeln nur vorhandene Fakten.
- Kein geändertes Crawl-Verhalten: Abrufe, Reihenfolge, Tabellenzeilen und Exporte bleiben gleich.

## Was die Crawl-Datei zusätzlich festhält

Alle drei Angaben sind Zeilen in der bestehenden Tabelle `url_flags` (`PRIMARY KEY (url_id, flag)`, Index nach `flag`).
Exporte, Tabs, MCP und Leseschnittstelle lesen nur namentlich genannte Flags; diese drei liest nur `restrictions`.

| Flag | Wert | Wer schreibt | Warum |
|---|---|---|---|
| `url_limit` | `folder_depth`, `query_params` oder `url_length` | Frontier (`discover_plain`), wenn eine neue URL mit Grund `url_limit` aufgenommen wird; gleiche Prüfreihenfolge wie die Ereigniszähler `skipped_*` | Der Grund `url_limit` fasst drei Grenzen zusammen. `not_crawled_reason` bleibt `url_limit`, damit Tabellen, MCP und Exporte unverändert bleiben. |
| `body_truncated` | – | Writer (`writer_m2::write_ext`): gesetzt bei `crawl.truncated = true`, entfernt bei `false` oder wenn ein Neuabruf den Fakt nicht mehr liefert | Spiegel des Zusatzfakts. `url_ext` hat keinen Index nach Schlüssel; über `url_flags_flag` bleibt die Zählung auch in großen Dateien schnell. |
| `links_capped` | – | wie oben aus `crawl.links_truncated` | wie oben |

- Die Migration 0009 trägt `body_truncated` und `links_capped` für bestehende Zeilen einmal nach.
- `url_limit` lässt sich für alte Zeilen nicht nachtragen. Für Zeilen mit Grund `url_limit` ohne Flag (Crawl vor
  Schema 9 begonnen, danach fortgesetzt) bestimmt `legacy_url_limit_kind` die Grenze erneut:
  - aus der gespeicherten URL, `folder_depth` und den Grenzen der eingebetteten Konfiguration;
  - in der Reihenfolge der Engine;
  - passt keine Grenze mehr (in der Pause gelockert), zählt die Zeile nicht.

## Wegen des Schema-Wechsels angepasste Tests und Fixtures

Nach dem Muster von `e4a3439d`. Die Goldens wachsen nur um Zeilen, außer der Zeile `schema_version`, die wie bei
S2 und S1d von 8 auf 9 springt.

| Datei | Änderung |
|---|---|
| `crates/os-store/tests/compat_archive.rs` | `SCHEMA_VERSION == 9`, Schleife `1..=9`, Fremd-WAL-Test auf `schema-v9` |
| `crates/os-app/tests/compat_archive.rs` | `1..=9` |
| `crates/os-store/src/ai/tests.rs` | `user_version` 8 → 9 (zwei Stellen) |
| `crates/os-store/tests/acceptance_f01_ai_schema.rs`, `acceptance_k10_requests.rs` | 8 → 9 |
| `crates/os-store/tests/read_api_manifest.rs` | migrierte v1/v2: die 17 Schlüssel NULL; abgeschlossene neue Datei: alle `0`, `hosts_given_up` NULL (nur ergänzt) |
| `crates/os-store/tests/read_api_views.rs`, `crates/os-cli/tests/read_api_export.rs` | `dump_views` ersetzt gesetzte CRAWL-154-Werte durch `<CRAWL-154>` (NULL bleibt NULL); Vergleich neu/migriert ersetzt diese 17 Zeilen wie bei `html_stored` |
| `tests/golden/out-m2-read-api/{out-basic-site.m2,out-basic-site,paused-crawl}.q.txt` | `schema_version` 8 → 9; je 17 Zeilen ergänzt (`<CRAWL-154>` bzw. NULL in der migrierten v2-Datei; `hosts_given_up` immer NULL) |
| `tests/fixtures/migrations/schema-v9/{crawl.ospider,internal_all.csv}` | neu: `generate.py --only-schema 9`, CSV als Kopie von v8; v1–v8 unverändert |
| `tests/fixtures/migrations/{generate.py,README.md,node/archive.test.mjs}` | `V9_MIGRATION`, `range(1, 10)`; Tabellenzeilen; `currentSchemaVersion() == 9`, Seeds `[5…9]` |
| KI-Fixtures (siehe unten) | 8 → 9 migriert |
| `docs/handbook/src/architecture/crawl-file.md` | Schema 9, Zeile 0009, Abschnitt „Rejection counters“ |

**KI-Fixtures** (`tests/fixtures/ai/f02b-acceptance/crawls/{current,previous}.ospider`, `tests/fixtures/ai/{log,suggest,v01-acceptance}/e2e/*.ospider`):
von 8 auf 9 migriert durch `openspider --load-crawl <kopie>` mit dem im Worktree gebauten Programm auf dem
Build-Rechner (je Exit 0). Der `iterdump`-Vergleich zeigt je Datei nur `crawl_meta.schema_version` 8 → 9 und die neue
Sicht `q_manifest`; `user_version = 9`. Keine Flags wurden nachgetragen, weil die Dateien keine abgeschnittenen Seiten
enthalten. Eine Notiz steht in `f02b-acceptance/README.md`. Der Grund ist derselbe wie bei S2 und S1d: MCP und Nur-Lesen
öffnen ältere Schemata nicht.

## Befehle und Exit-Codes (`$B/target-s3`)

Synchronisiert per `rsync` (ohne `target`, `node_modules`, `.git`). Jeder schwere Befehl lief unter
`lockf -k $B/heavy.lock` mit `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_TARGET_DIR=$B/target-s3`.

| Befehl | Exit |
|---|---|
| `cargo fmt --all --check` (nach `rustfmt` der eigenen Dateien auf dem Build-Rechner, zurückkopiert) | 0 |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 |
| `cargo build -p os-cli --bin openspider` | 0 (nur der bekannte Linker-Hinweis `__eh_frame section too large`) |
| `cargo test -p os-store -- --skip zeitbudget::` | 0 (darin `restrictions_manifest` 9/9) |
| `cargo test -p os-engine --test abweisungszaehler` | 0 (18/18, beim ersten Lauf) |
| `cargo test -p os-engine -- --skip zeitbudget::` | 0 |
| `cargo test -p os-cli -- --skip zeitbudget::` | 0 |
| `cargo test -p os-mcp -- --skip zeitbudget::` | 0 |
| `cargo test -p os-fetch -- --skip zeitbudget::` | 0 |
| `cargo test -p os-app --test zielschutz_app --test compat_archive --test crawl_cmd_open --test crawl_future_size --test cmd_mcp_service --test acceptance_f02b_app --test ai_log --test ai_suggest_v01 --test acceptance_v01_e2e_fixture --test active_owner_app --test cmd_crawl_add_m2 --test acceptance_fix_sel_mutations --test session_feed --test b4_startfix --test beta_stop -- --skip zeitbudget::` | 0 |
| `cargo test -p os-analyze --test compare_classify` | 0 |
| `cargo test -p os-loadtest --test gen_ui_large_fixture` | 0 |
| `cargo test -p os-export --test abweisungszaehler_uebersicht --test reports_overview` | 0 (Golden von Hand, ohne `UPDATE_GOLDEN`) |
| `openspider --load-crawl` auf Kopien der fünf KI-Fixtures (Migration) | 0 je Datei |
| lokal: `python3 tests/fixtures/migrations/generate.py --only-schema 9` | 0 |
| lokal: `node --test tests/fixtures/migrations/node/archive.test.mjs` | 0 (4/4) |
| lokal: `node --test packaging/docker/docker.test.mjs` | 0 (21/21) |

Die Testläufe von os-cli, os-mcp, os-fetch, os-app, os-analyze und os-loadtest zusammen: 1026 bestanden, 0
fehlgeschlagen. Kein bestehender Test wurde gelockert. Rot war unterwegs nichts. Danach ist `$B/target-s3` gelöscht;
sonst ist auf dem Build-Rechner nichts geändert (nur die eigenen Protokolle `$B/wt/s3-*.log`).

## Geänderte Dateien

- Neu:
  - `crates/os-store/migrations/0009_restrictions.sql`
  - `crates/os-store/src/restrictions.rs`
  - `crates/os-store/tests/restrictions_manifest.rs`
  - `crates/os-engine/tests/abweisungszaehler.rs`
  - `crates/os-export/tests/abweisungszaehler_uebersicht.rs`
  - `tests/fixtures/crawl-limits/*/scenario.toml` (14)
  - `tests/golden/crawl-limits/overview-skipped.txt`
  - `tests/fixtures/migrations/schema-v9/{crawl.ospider,internal_all.csv}`
  - dieser Bericht
- Geändert, Code:
  - `crates/os-model/src/ext.rs` (Flag-Konstanten)
  - `crates/os-store/src/{lib,meta,writer,writer_m2,read_api,schema}.rs`
  - `crates/os-engine/src/frontier.rs`
- Geändert, Tests, Goldens, Fixtures und Doku: alle Dateien aus der Tabelle „Wegen des Schema-Wechsels …“.
- Nicht angefasst:
  - `Cargo.toml`, `Cargo.lock`, `package.json`
  - `CHANGELOG.md`, `docs/release/`, die Spec
  - die App-UI und die CI-Laufgrenzen
  - Dateien `acceptance_s*`

## Abweichungen

- **Fixtures**: `crawl-limits` gab es nicht. Neu sind 14 Szenarien unter `tests/fixtures/crawl-limits/`, nach Grund
  benannt statt eines Szenarios je Spec-Name:
  - `ohne-grenzen`, `tiefe`, `tiefe-kuerzer`
  - `ordnertiefe`, `parameter`, `url-laenge`, `weiterleitungen`
  - `sitzungsschutz`, `robots`, `robots-503`
  - `abgeschnitten`, `linkdeckel`, `zielschutz`, `liste`

  `crawl-trap` gehört zu S4 und ist nicht angelegt.
- **Kriterium „Pausierter Crawl einer älteren Version …“**: Das läuft mit `SimFetcher`, nicht gegen die Testsite, weil
  `schema-v2.ospider` auf `https://site.test/p*` verweist.
- **`tiefe-kuerzer`**: Die Reihenfolge „erst abgewiesen, dann über den kürzeren Weg“ entsteht durch eine Antwortpause
  von 3 s auf `/langsam` bei zwei Threads. Das ist kein Zeitbudget, sondern nur eine Reihenfolge. Die Abweisung belegt
  das Ereignis `skipped_depth_limit = 1`.

## Unklarheiten in der Spec

1. `pages_truncated` sagt „abgerufene interne Seiten“. Umgesetzt sind nur interne **HTML**-Seiten: Die Begründung
   („Links hinter der Schnittstelle fehlen“) betrifft nur Seiten, deren Links gelesen werden, und `queue_remaining`
   unterscheidet ausdrücklich „Seiten und Ressourcen“. Ein abgeschnittenes Bild zählt nicht. `pages_links_capped` ist
   nicht eingeschränkt; Links verwirft nur der Parser von Seiten. Bitte bestätigen.
2. **Listenmodus mit Tiefe > 0**: Die Spec nimmt nur „Tiefe 0“ aus. Eine Abweisung jenseits einer eingestellten
   Listentiefe ≥ 1 (Grund `list_mode_depth`, Tiefe ≥ 2) zählt als `discarded_depth_limit`. Bitte bestätigen.
3. **Konfiguration in der Pause geändert**: Wird in der Pause die Konfiguration geändert (`refilter_config_queue`
   nimmt URLs aus der Warteschlange), stimmen die Pausenwerte bis zum nächsten Ende nicht mehr mit der Datei überein.
   Sie werden erst beim nächsten Ende oder bei der nächsten Pause neu gebildet. Die Spec sagt dazu nichts.
4. Offener Punkt 6 der Spec (Grund je URL in `q_urls`) bleibt offen. Das Flag `url_limit` ist intern und nicht Teil der
   Leseschnittstelle.

## Hinweise für S4

- **Neue Gründe**:
  - in `restrictions::DISCARD_REASONS` eintragen (Grund → Schlüssel);
  - in `compute` die Liste der Gründe im `IN (…)` und das `match` ergänzen;
  - die Konstanten `discarded_pattern_cap`/`discarded_trap_guard = 0` am Ende von `compute` ersetzen.
- **`trap_patterns`**: in `compute` `SELECT count(DISTINCT pattern) FROM q_trap_evidence WHERE braked = 1` (bzw. aus der
  zugrunde liegenden Tabelle) statt `0`. Das Kriterium dazu gehört S4.
- **Die Sicht `q_manifest` muss nicht neu angelegt werden**: Die Schlüssel stehen schon drin und lesen `crawl_meta`.
- **Ein neuer Grund in `NotCrawledReason`** braucht kein Flag, wenn er eindeutig ist.
- **Goldens**: `dump_views` normalisiert alle `restrictions::KEYS`.
