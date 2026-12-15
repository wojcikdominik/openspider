# S1d – unabhängige Abnahmetests (OUT-275 Fortsetzen, Manifest, Docker-Vorgabe)

Stand 14.12.2026, Zweig `paket/s1d-fortsetzen-tests` (Bauerstand `a18513b6`). Erwartungswerte nur aus
`docs/spec/06-output-ops.md` (OUT-275 inkl. Klärungen 7, 8, 14; OUT-274 Nachtrag 14.12.2026; OUT-233/234) und
`docs/plan/serverbetrieb.md`. Bauerbericht und die in S1d geänderten/neuen Testdateien des Bauers wurden nicht gelesen.

## Testdateien

- `crates/os-cli/tests/acceptance_s1d_cli.rs` – Binary `openspider`, `openspider mcp` (STDIO), `os-testsite` mit Request-Log
- `crates/os-app/tests/acceptance_s1d_app.rs` – App-Kommandos über den Dispatcher; Crawl-Dateien aus der echten CLI im Prozess (`os_cli::main_entry`)
- `packaging/docker/acceptance-s1d-docker.test.mjs` – statische Prüfung von `Dockerfile` und `smoke.mjs` (`node --test`, ohne Docker)

Aufbau geschützter Crawls: Loopback-Fixture unter `eigen.test:<port>` (Host-Auflösung `eigen.test=127.0.0.1` ohne Port in der eingebetteten `.osconfig`) mit Positivliste `eigen.test:<port>`; ohne Positivliste wird derselbe Host abgelehnt, der Request-Zähler zeigt also, ob ein Lauf geschützt war. Pausieren per SIGINT (Exit 130). Kindprozesse mit eigenem `OPENSPIDER_HOME` und ohne geerbte `OPENSPIDER_*`-/Proxy-Variablen; die App-Tests laufen seriell und bereinigen die Prozessumgebung.

## Ergebnis

| Prüfpunkt | Test | Ergebnis |
|---|---|---|
| 1 Manifest ohne Schalter: `allow`/`0`, beide Schlüssel genau einmal, `read_api_version = 1` | `without_switch_the_manifest_says_allow_and_0_and_read_api_stays_1` | grün |
| 1 Manifest mit `block` (Start-URL Loopback, 0 Requests): `block`/`0` | `a_block_crawl_without_allow_list_says_block_and_0` | grün |
| 1 Manifest mit `block` + Positivliste: `block`/`1`; Hostname der Liste weder im Manifest noch in `q_config` | `block_with_allow_list_says_block_and_1_and_the_list_is_not_in_the_file` | grün |
| 1 Positivliste ohne `block` (Klärung 14): Hinweis auf stderr, `allow`/`0`; ungültiger Eintrag `localhost` → Exit 2, 0 Requests, keine Datei | `allow_list_without_block_has_no_effect_on_the_manifest_and_bad_entries_still_exit_2` | grün |
| 2 `--resume` eines `block`-Crawls ohne `block` (ohne Angabe, nur Positivliste, `--private-targets allow`, `OPENSPIDER_PRIVATE_TARGETS=allow`) → Exit 2, Hinweis, 0 Requests, Manifest und `q_urls` unverändert; danach mit `block` fortgesetzt bis `queue_empty`, Manifest `block`/`1` | `resume_of_a_block_crawl_without_block_exits_2_before_any_request_and_with_block_continues` | grün |
| 2 Fortsetzen mit `OPENSPIDER_PRIVATE_TARGETS=block` ohne Positivliste: Liste des ersten Laufs wirkt nicht weiter (0 Requests, Zeilen „Blocked (private target)“), Manifest `block`/`1` (Oder über alle Läufe) | `resume_with_block_from_the_environment_uses_only_the_current_allow_list` | grün |
| 2 Beginn `allow`, Fortsetzen `block` → Manifest `allow`/`0`, Fortsetzen trotzdem geschützt (0 Requests an Loopback) | `a_crawl_begun_with_allow_and_resumed_with_block_says_allow_but_is_protected` | grün |
| 2 Beginn `allow`, Fortsetzen `block` + Positivliste → gelisteter Host wird weiter abgerufen, Manifest `allow`/`1` | `an_allow_list_in_a_later_protected_run_sets_exceptions_to_1` | grün |
| 2 Proxy-Regel beim Fortsetzen: `HTTPS_PROXY`, `all_proxy` mit `NO_PROXY=*` → Exit 2, 0 Requests, Datei unverändert; danach ohne Proxy fortsetzbar | `resume_with_block_and_a_proxy_variable_exits_2_before_any_request` | grün |
| 3 Ältere Datei (`crawl-files/schema-v2.ospider`, `migrations/schema-v7/crawl.ospider`, Kopie im Temp-Ordner) nach dem Öffnen: Schlüssel vorhanden, nie `block` | `an_older_crawl_file_never_reads_as_block_after_opening` | grün (beobachtet: beide Schlüssel `NULL`, siehe Unklarheit 1) |
| 4 MCP STDIO `resume_crawl` eines `block`-Crawls mit `allow_private_targets = true`: angenommen, Ende `Completed`, 0 Requests, Zeilen „Blocked (private target)“, Manifest `block` | `mcp_resumes_a_block_crawl_protected_even_with_allow_private_targets` | grün |
| 4 MCP-Crawl mit `allow_private_targets = true`, im CLI mit `block` fortgesetzt → `allow`/`0` (Klärung 8), 0 Requests | `an_mcp_crawl_with_allow_private_targets_counts_as_allow_after_a_block_resume` | grün |
| 5 App `crawl.resume` (block) → Fehler `err-crawl-private-targets` (Permission), 0 Requests, Datei unverändert, Text in de und en | `the_app_refuses_resume_of_a_block_crawl_with_a_notice` | grün |
| 5 App `crawl.addUrls` (block) → dito | `the_app_refuses_add_urls_on_a_block_crawl_with_a_notice` | grün |
| 5 App `crawl.recrawl` (block) → dito | `the_app_refuses_recrawl_on_a_block_crawl_with_a_notice` | grün |
| 5 Gegenprobe `allow`-Crawl: Neu crawlen und URLs hinzufügen rufen ab, Fortsetzen wird angenommen | `for_an_allow_crawl_resume_add_urls_and_recrawl_work_as_before` | grün |
| 6 Dockerfile: letzte Stufe `ENV OPENSPIDER_PRIVATE_TARGETS=block`, keine abweichende Zuweisung | `S1d Docker: die letzte Stufe setzt …` | grün |
| 6 Kein `ARG`, keine Variable im Wert, kein `RUN` berührt die Variable | `S1d Docker: kein ARG …` | grün |
| 6 Einstiegspunkt Exec-Form `tini -- openspider`, kein Skript/keine Shell; kopierte Dateien setzen die Variable nicht | `S1d Docker: der Einstiegspunkt ist das Binary …` | grün |
| 6 smoke.mjs: jeder Crawl-Aufruf mit `-e OPENSPIDER_PRIVATE_TARGETS=allow`, genau einer ohne (Vorgabe-Fall), Abschaltung nie per Schalter | `S1d Docker: der Smoke-Test schaltet …` | grün |
| 6 smoke.mjs `blockedByDefault`: verlangt genau Start-URL mit 0/„Blocked (private target)“ und 0 Requests | `S1d Docker: die Auswertung des Vorgabe-Falls …` | grün |

Summe: 21 grün (12 CLI, 4 App, 5 Node), 0 rot.

## Befunde gegen die Spec

Keine roten Tests.

## Nicht geprüft (mit Grund)

- **MCP-Server der Desktop-App** (Klärung 7 „MCP … in der App setzt geschützt fort“): kein vorhandenes Testmuster ohne größeren Aufbau; geprüft ist nur `openspider mcp` (STDIO).
- **App: Übernehmen eines verwaisten CLI-Crawls** (OUT-286): verlangt einen per SIGKILL abgebrochenen CLI-Prozess und Ablauf des Heartbeats; os-app hat kein `libc` und keinen Zugriff auf das Binary – ausgelassen. Der Fortsetzen-Fall ist mit einer per `set_meta("state","Paused")` pausierten Datei abgedeckt (Muster aus bestehenden Tests).
- **„Engine weist jeden Weg ab, wenn der Abruf keinen Schutz meldet“** (Klärung 7, letzter Satz): interne Schnittstelle, von außen nicht ohne Kenntnis der Engine-Interna erreichbar.
- **Docker-Laufzeitverhalten** (Image bauen/starten): laut Auftrag kein Docker; nur statisch.
- **MCP-Start eines geschützten Crawls → Manifest `block`**: bräuchte einen Hostnamen, den `openspider mcp` ohne Positivliste und ohne echte Namensauflösung abrufen kann; ein Loopback-Literal wird vor dem Start abgelehnt (Klärung 2), es entsteht keine Datei.

## Annahmen

- Der Standard-Proxymodus im CLI ist „System“ (CRAWL-122); auf dem Build-Rechner ist kein System-Proxy gesetzt.
- Positivliste ohne `block` „galt“ nicht (Klärung 14: „ohne Wirkung“) → `private_targets_exceptions = 0`.
- „Hinweis“ heißt: nicht leeres stderr (CLI) bzw. Fehler mit i18n-Schlüssel, dessen Text in `de.ftl` und `en.ftl` steht (App). Wortlaut legt die Spec nicht fest.
- Die Host-Auflösung aus `--config` ist in der Crawl-Datei eingebettet und gilt beim Fortsetzen über MCP (bestätigt: 0 Requests und Zeilen „Blocked (private target)“ statt DNS-Fehlern).

## Spec-Unklarheiten

1. **Ältere Datei nach dem Öffnen:** Der Auftrag erwartet `private_targets = allow` (Klärung 8). Die Spec sagt aber auch „`NULL` für Dateien, die sie nicht kennen“ (OUT-275 Ausgabe), und OUT-233 verlangt für migrierte Dateien `NULL` bei Werten, die die alte Datei nicht kennt. Klärung 8 regelt nur, wie der frühere Lauf beim nächsten Lauf zählt. **Beobachtet:** nach der Migration beide Schlüssel `NULL`. Der Test lässt `NULL` oder `allow` zu (nie `block`); sollte nach dem bloßen Öffnen `allow` gelten, bitte in der Spec festhalten.
2. Klärung 14 sagt nicht ausdrücklich, ob eine wirkungslose Positivliste `private_targets_exceptions` setzt; getestet mit `0` (siehe Annahmen), das Verhalten stimmt damit überein.

## Befehle (Build-Rechner, `CARGO_TARGET_DIR=$B/target-s1d-tests`, je unter `heavy.lock`)

| Schritt | Befehl | Exit |
|---|---|---|
| fmt | `cargo fmt --all --check` | 0 |
| Build | `cargo build -p os-cli --bin openspider` | 0 |
| Clippy CLI | `cargo clippy -p os-cli --all-targets -- -D warnings` | 101, 101 (eigene Fehler: Namensschatten, `type_complexity`), nach Korrektur 0 |
| Test CLI | `cargo test -p os-cli --test acceptance_s1d_cli -- --test-threads=2` | 0 (12 passed) |
| Test CLI (Ausgabe Altdatei) | `cargo test -p os-cli --test acceptance_s1d_cli an_older -- --nocapture` | 0 |
| Clippy App | `cargo clippy -p os-app --all-targets -- -D warnings` | 0 |
| Test App | `cargo test -p os-app --test acceptance_s1d_app -- --nocapture` | 0 (4 passed) |
| fmt (nach Korrektur) | `cargo fmt --all --check` | 0 |
| Node (lokal) | `node --test packaging/docker/acceptance-s1d-docker.test.mjs` | 0 (5 passed) |

`$B/target-s1d-tests` wurde danach gelöscht.
