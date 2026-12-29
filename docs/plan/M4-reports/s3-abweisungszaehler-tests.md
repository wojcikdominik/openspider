# S3 Abweisungszähler – unabhängige Abnahmetests (CRAWL-154)

Testagent ohne Kontext des Bauers; Erwartungswerte nur aus `docs/spec` (CRAWL-154, OUT-233, OUT-234, CRAWL-028,
CRAWL-030, CRAWL-067, -069, -070, -072, -073, -074, -075, CRAWL-100, CRAWL-101, OUT-275) und den eigenen Fixtures.
Nicht gelesen: Bauerbericht, `tests/fixtures/crawl-limits/`, die in S3 neu angelegten oder geänderten Testdateien,
`crates/os-store/src/restrictions.rs`, `acceptance_s1*`/`acceptance_s2*`/`zielschutz_*`.

Testdatei: `crates/os-cli/tests/acceptance_s3_abweisungszaehler.rs` (erste Zeile `// acceptance: independent`, jeder
Test `// spec: CRAWL-154`). Die Fixtures entstehen zur Laufzeit als `scenario.toml` im Temp-Ordner. Hosts unter
`.test`, per `--resolve` auf den Fixture-Server auf Loopback gelenkt. Jeder Kindprozess hat einen eigenen Datenordner
und eine Umgebung ohne geerbte `OPENSPIDER_*`- und Proxy-Variablen. Gelesen wird über `q_manifest` und `q_urls`.
Keine Wanduhr-Budgets: nur Wartepunkte (bis 60 s, dann Abbruch).

## Ergebnis je Prüfpunkt

| # | Prüfpunkt | Test | Erwartung (aus der Fixture) | Ergebnis |
|---|---|---|---|---|
| 1 | Ohne Grenze, Warteschlange leer | `without_any_limit_all_counters_are_zero_and_restricted_is_zero` | alle Zähler 0, `hosts_given_up` NULL, `restricted = 0`, `complete` | grün |
| 2 | Crawl-Tiefe | `depth_limit_counts_distinct_internal_urls_beyond_the_depth` | Tiefe 1, 4 verschiedene URLs der Tiefe 2 → `discarded_depth_limit = 4` | grün |
| 2 | Ordnertiefe | `folder_depth_limit_counts_the_rejected_internal_urls` | Grenze 1: 4 URLs mit Ordnertiefe 2–3 → 4 | grün |
| 2 | Query-Parameter | `query_parameter_limit_counts_the_rejected_internal_urls` | Grenze 2: 3 URLs mit 3–4 Parametern → 3 | grün |
| 2 | URL-Länge | `url_length_limit_counts_the_rejected_internal_urls` | Grenze 60: URLs mit 61 und 75 Zeichen → 2 | grün |
| 2 | Weiterleitungsgrenze | `redirect_limit_counts_the_unfollowed_internal_targets` | Grenze 2, zwei Ketten, je ein nicht verfolgtes Ziel → 2 | grün |
| 2 | robots.txt nicht erreichbar (503) | `robots_txt_with_503_counts_blocked_unreachable_and_sets_restricted` | Listenmodus, Respektieren, 2 URLs auf `bad.test` → `blocked_robots_unreachable = 2`, `restricted = 1` | grün |
| 2 | Abgeschnittene Seite | `truncated_pages_are_counted` | 2 KB, zwei Seiten zu je rund 200 KB → `pages_truncated = 2` | grün |
| 2 | Links pro URL | `pages_with_capped_links_are_counted` | Grenze 3, Seiten mit 5 und 4 Links → `pages_links_capped = 2` | grün |
| 3 | Von 100 Seiten verlinkt zählt einmal | `a_rejected_url_linked_from_100_pages_counts_once` | `/p1`–`/p100` verlinken `/deep` → 1 | grün |
| 3 | Erst abgewiesen, später abgerufen zählt nicht | `a_url_first_rejected_at_the_depth_limit_and_fetched_later_does_not_count` | `/x` abgewiesen (Tiefe 2), danach über Weiterleitung (CRAWL-030) abgerufen; nur `/y` zählt → 1 | grün |
| 4 | Externe URLs an Grenzen | `external_urls_failing_at_limits_change_no_counter` | 5 Grenzen und robots.txt 503, nur externe Ziele verletzen sie → alle 0 | grün |
| 5 | Listenmodus, Tiefe 0 | `list_mode_depth_zero_does_not_count_as_depth_limit` | `discarded_depth_limit = 0`, `restricted = 0` | grün |
| 6 | Ende an `--max-urls` | `ending_at_the_url_limit_reports_the_waiting_internal_urls` | `limit_reached`/`limited`, `queue_remaining` = 6 − abgerufene Seiten laut Request-Log, `restricted = 1` | grün |
| 7 | Pause, Lesen während Running, Fortsetzen | `pause_carries_the_state_of_the_pause_running_reads_null_and_resume_matches_an_uninterrupted_run` | Running: alle 17 Schlüssel NULL (zweiter Prozess); Pause: `queue_remaining = 3`, `discarded_depth_limit = 1`; Ende: gleiche Werte wie ein Lauf ohne Pause (`discarded_depth_limit = 4`) | grün |
| 8 | `blocked_robots`, Anzeige an und aus; nur Regel + Ausschluss | `blocked_robots_matches_the_rows_when_shown_and_keeps_its_value_when_hidden` | 3 gesperrte interne URLs; an: 3 Zeilen „Blocked by Robots.txt“, aus: 0 Zeilen; beide Male `blocked_robots = 3`, `restricted = 0` | grün |
| 9 | `blocked_private_target` | `private_target_rejections_count_internal_urls_only` | `block`, Positivliste `site.test:<P>`; 3 interne Ziele auf `site.test:<P2>` (anderer Port = intern, CRAWL-006 Q3) → 3; externe abgelehnte Ziele zählen nicht; 0 Requests an alle abgelehnten Ziele | grün |
| 10 | Migrierte ältere Dateien | `migrated_older_files_have_all_new_keys_null` | Schema v1, v2, v5-html, v6-html, `migrations/schema-v1`–`v8`, alle `migrations/releases/*`: alle 17 Schlüssel NULL | grün |
| 11 | `manifest_version`, `read_api_version`, `state`/`end_reason`/`completeness` | in allen Tests oben (`assert_frame`) | `1`, `1`, Werte nach der Regel aus OUT-233 | grün |

18 Tests, alle grün; es gibt keine roten.

In jedem Test von Punkt 2 bis 9 prüft `assert_counters` alle 17 Schlüssel: Der genannte Zähler hat den erwarteten
Wert, alle anderen sind `0`, `hosts_given_up` ist NULL, und `restricted` folgt der Regel „mit ja markierter Wert > 0“.
Wo es sinnvoll ist, belegt das Request-Log der Testsite die Voraussetzung: abgewiesene URLs wurden nicht angefragt, und
die Reihenfolge der Anfragen stimmt.

## Befunde gegen die Spec

Keine. Alle geprüften Kriterien verhalten sich wie in der Spec beschrieben.

## Nicht geprüft

- **`discarded_session_guard`:** Dafür bräuchte es eine Fixture mit Formular-Anmeldung samt Session-Schutz. Das ist
  nicht mit vertretbarem Aufwand machbar, und die Spec beschreibt den Auslöser im Eintrag nicht genauer.
- **`discarded_pattern_cap`, `discarded_trap_guard`, `trap_patterns`, `q_trap_evidence`:** Bis S4 sind die Werte nach
  Festlegung `0`. Das ist in jedem Test über `assert_counters` mitgeprüft; das Kriterium zu `q_trap_evidence` ist es
  nicht.
- **`hosts_given_up`:** Nur als NULL geprüft, weil CRAWL-149 nicht umgesetzt ist.
- **Älterer pausierter Crawl, migriert und zu Ende gecrawlt:** Die vorhandenen pausierten Altdateien
  (`crawl-files/schema-v1/v2.ospider`) crawlen `https://site.test`. Zum Fortsetzen bräuchte der Fixture-Server TLS
  mit einem vertrauenswürdigen Testzertifikat für das CLI. Außerdem legt die Spec „Werte, die zur Datei passen“ nicht
  zahlenmäßig fest. Ausgelassen.
- **Golden „Durch Limits übersprungen“:** Das prüft der Bauer mit den Fixtures `crawl-limits`, die ich nicht lesen
  durfte.
- **„Kürzerer Weg“ über reine Links:** Mit einem Thread arbeitet der Crawl in Breitensuche. Eine URL kann dabei nicht
  zuerst über einen längeren und danach über einen kürzeren Link-Weg gefunden werden. Den Fall „erst abgewiesen, später
  doch abgerufen“ stellt deshalb die Weiterleitung mit „Weiterleitungen immer folgen“ (CRAWL-030) her. Dass die
  Abweisung vor dem Abruf geschah, belegt die Reihenfolge im Request-Log.

## Annahmen

- Konfigurationsschlüssel: `limits.max_depth`, `limits.max_folder_depth`, `limits.max_query_params`,
  `limits.max_url_length`, `limits.max_redirects`, `limits.max_page_kb`, `limits.max_links_per_url`,
  `advanced.always_follow_redirects`, `robots.mode`, `robots.retries`, `robots.show_blocked_internal`,
  `scope.exclude`, `speed.threads`.
- `robots.retries=0` verkürzt den 503-Fall. Die Policy „Host als gesperrt behandeln“ bleibt Standard.
- Bei `--max-urls` legt die Spec nicht fest, ob der Abruf der robots.txt zur Grenze zählt. Die Erwartung für
  `queue_remaining` wird deshalb aus dem Request-Log gezählt (6 − abgerufene Seiten) und nicht als feste Zahl gesetzt.
- Pause: Die Seite `/slow` antwortet nach 8 s. Ein Wartepunkt im Request-Log erkennt die laufende Anfrage, dann liest
  der Test das Manifest und sendet SIGINT. Nach CRAWL-126 wird die laufende Anfrage zu Ende geführt. Ob die Pause vor
  `/p1` griff, belegt das Request-Log.
- Zielschutz: `--resolve *.test=127.0.0.1` ohne Port (OUT-275 Klärung 6). Die Ports trägt der Fixture-Server über
  `{{PORT}}`/`{{PORT2}}` in die Seiten ein.

## Befehle (Build-Rechner, eigenes Zielverzeichnis `$B/target-s3-tests`)

| Schritt | Befehl | Exit |
|---|---|---|
| Bauen | `cargo build -p os-cli --bin openspider` | 0 |
| Tests | `cargo test -p os-cli --test acceptance_s3_abweisungszaehler -- --test-threads=4` | 0 (18 passed, 24 s) |
| Format | `cargo fmt --all --check` | 0 |
| Clippy | `cargo clippy -p os-cli --all-targets -- -D warnings` | 0 |

## Spec-Unklarheiten

1. **„Kürzerer Weg“ im Kriterium 3:** Mit einem Thread und Breitensuche lässt sich der Fall über reine Links nicht
   herstellen. Vorschlag: Das Kriterium nennt den Weg über eine Weiterleitung (CRAWL-030) oder über eine Sitemap.
2. **Zählt robots.txt in die URL-Grenze (CRAWL-066)?** Davon hängt der exakte Wert von `queue_remaining` am
   `--max-urls`-Ende ab. Die Spec sagt dazu nichts.
3. **Session-Schutz:** In CRAWL-154 fehlt ein Verweis auf den Eintrag, der den Session-Schutz bei Formular-Anmeldung
   beschreibt. Für einen Test ist sein Auslöser nicht eindeutig.
4. **„Werte, die zur Datei passen“** (älterer pausierter Crawl, migriert und zu Ende gecrawlt): Es fehlt eine
   prüfbare Regel, etwa „gleich den Werten eines neuen Crawls derselben Fixture“.
