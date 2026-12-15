# S1b – unabhängige Abnahmetests (Zielschutz im CLI, OUT-275)

Testagent ohne Kontext des Bauers. Die Erwartungen kommen nur aus `docs/spec/06-output-ops.md` OUT-275 (einschließlich der Klärungen 1–14), aus `docs/spec/10-agent-interface.md` AGENT-020 und aus `docs/plan/serverbetrieb.md` („Teilpakete von S1“). Gelesen wurden nur die Hilfetexte der Schalter in `crates/os-cli/src/args.rs`, aber nicht die Tests, die Fixtures, `targets.rs` oder der Bericht des Bauers.

Alles läuft über das Binary `openspider` als Kindprozess:

- Jeder Aufruf hat einen eigenen Datenordner.
- Die Umgebung ist bereinigt: Geerbte `OPENSPIDER_*`-Variablen und alle Proxy-Variablen in Groß- und Kleinschreibung werden entfernt.
- Geprüft werden Exit-Code und stderr. Danach liest der Test `q_urls`/`q_manifest` der Crawl-Datei über eine eigene Read-only-Verbindung (`os_store::CrawlFile`).
- Gezählt wird am Request-Log und an den Verbindungszählern von `os-testsite`. Den Proxy ersetzt ein eigener TCP-Zähler.

Die Fixtures entstehen je Test im Temp-Ordner, weil die Seiten die Ports eines zweiten Servers enthalten. Es gibt keine neuen Fixture-Dateien im Repository.

## Dateien

- `crates/os-cli/tests/acceptance_s1b_support/mod.rs`: Hilfen (bereinigter Aufruf, Fixture-Server im Temp-Ordner, `q_urls`, TCP-Zähler)
- `crates/os-cli/tests/acceptance_s1b_cli.rs`: Schalter, Variable, Start-URL, Schreibweisen, Positivliste (22 Tests)
- `crates/os-cli/tests/acceptance_s1b_zwecke.rs`: Abrufzwecke, Umwege, Proxy, Gegentest zur Testschnittstelle (16 Tests)
- `crates/os-cli/tests/acceptance_s1b_mcp.rs`: Vorrang der Variable für `openspider mcp` über STDIO (5 Tests)

Der MCP-Fall liegt in `os-cli`, weil nur dort das Binary (`CARGO_BIN_EXE_openspider`) verfügbar ist.

## Prüfpunkte → Tests → Ergebnis

| # | Prüfpunkt (Spec-Stelle) | Test | Ergebnis |
|---|---|---|---|
| 1 | Ohne Schalter und Variable wie bisher („Ohne Schalter ändert sich nichts“) | `without_switch_and_variable_a_loopback_crawl_runs_as_before`, `variable_allow_and_switch_allow_change_nothing` | grün |
| 2 | Start-URL `127.0.0.1` unter `block`: eine URL, Status 0, „Blocked (private target)“, `state = Completed`, Exit 0, Warnung mit Host und Grund, 0 Requests und 0 Verbindungen (Kriterium 2, Ausgabe „Start-URL betroffen“) | `blocked_start_url_ends_regularly_with_one_blocked_url_and_a_warning` | grün |
| 2 | dasselbe mit `--fail-on-start-error` → Exit 0 | `blocked_start_url_with_fail_on_start_error_still_exits_0` | grün |
| 3 | Schreibweisen: `127.0.0.1`, `[::1]`, `[::ffff:127.0.0.1]`, `2130706433`, `0x7f.0.0.1`, `0177.0.0.1`, `127.1`, `[::ffff:7f00:1]`, `localhost`, `LOCALHOST` → gesperrt, 0 Requests (Kriterium „Schreibweisen“) | `every_spelling_of_loopback_in_the_start_url_is_blocked` | grün |
| 3 | Hostname mit `--resolve` auf Loopback, nicht gelistet → gesperrt (Klärung 6) | `a_hostname_resolving_to_loopback_is_blocked_without_a_list_entry` | grün |
| 4 | `--allow-private-host eigen.test:<port>` → Crawl läuft vollständig | `a_listed_host_with_port_is_crawled_completely` | grün |
| 4 | Port-Grenze: Eintrag ohne Port öffnet `:<port>` nicht; Eintrag mit anderem Port öffnet nicht | `an_entry_without_port_does_not_open_other_ports`, `an_entry_with_port_does_not_open_another_port` | grün |
| 4 | Groß-/Kleinschreibung, Punkt am Ende (Klärung 4) | `list_entries_match_without_case_and_without_trailing_dot` | grün |
| 4 | `sub.eigen.test` ist nicht gelistet | `a_subdomain_of_a_listed_host_is_not_listed` | grün |
| 4 | IDN als Eintrag in Unicode und Punycode, URL ebenfalls in beiden Formen; anderer IDN trifft nicht | `idn_entries_match_in_unicode_and_punycode` | grün |
| 4 | `OPENSPIDER_ALLOW_PRIVATE_HOSTS` wirkt wie der Schalter, Komma-Liste, Vereinigung beider Quellen | `the_variable_lists_hosts_like_the_switch_and_both_are_united` | grün |
| 4 | Variable gesetzt und leer → keine Einträge, kein Fehler (Klärung 4) | `an_empty_list_variable_means_no_entries_and_no_error` | grün |
| 4 | Ungültige Einträge über Schalter **und** Variable → Exit 2, keine Crawl-Datei, 0 Requests, Eintrag in der Meldung. Geprüft: IPv4, IPv4 mit Port, `::1`, `[::1]`, `[::1]:p`, `2130706433`, `0x7f.0.0.1`, `localhost`, `localhost:p`, `LOCALHOST`, `x.localhost`, `*.eigen.test`, `*`, `eigen.*`, Ports 0/65536/99999, leerer Eintrag (Kriterium „Ungültiger Eintrag“, Klärung 12) | `invalid_list_entries_exit_2_before_the_crawl_and_name_the_entry` | grün |
| 4 | Leeres Element `a,,b`, Komma am Ende oder Anfang → Exit 2 (Klärung 4) | `an_empty_element_in_the_list_variable_exits_2` | grün |
| 4 | Ohne `block` werden die Einträge geprüft (ungültig → Exit 2). Gültige Einträge sind wirkungslos und erzeugen einen Hinweis (Klärung 14) | `list_entries_without_block_are_validated_but_have_no_effect` | grün |
| 4 | Gelisteter Host, der auf `169.254.169.254` auflöst → gesperrt (Klärung 1) | `a_listed_host_resolving_to_link_local_stays_blocked` | grün |
| 5 | Variable `block` + Schalter `allow` → `block`, Hinweis nennt `OPENSPIDER_PRIVATE_TARGETS` | `variable_block_wins_over_switch_allow_with_a_hint` | grün |
| 5 | Variable `allow` + Schalter `block` → `block`, zusätzlicher Hinweis auf stderr | `switch_block_wins_over_variable_allow_with_a_hint` | grün |
| 5 | Variable `Block`, `BLOCK`, `1`, `on`, leer, `blok`, ` block`, `block `, `Allow`, `0`, `off`, `true` → Exit 2 ohne Crawl-Datei, jeweils mit und ohne Schalter | `invalid_values_of_the_variable_exit_2_before_the_crawl` | grün |
| 5 | Schalter mit ungültigem Wert → Exit 2 | `invalid_values_of_the_switch_exit_2` | grün |
| 6 | Jeder Abrufzweck auf einer erlaubten Seite. Links auf `127.0.0.1:<A>`, `fremd.test:<A>`, `eigen.test:<B>`, `sub.eigen.test:<A>`, `[::1]:<B>`, `2130706433:<B>`; Weiterleitungen auf `127.0.0.1:<B>`, `fremd.test:<B>` und `169.254.169.254`; CSS, Skript, Bild auf B → alle „Blocked (private target)“. B zählt 0 Requests und 0 Verbindungen (also auch keine robots.txt). A sieht nur Host `eigen.test` | `every_fetch_purpose_from_an_allowed_page_is_guarded` | grün |
| 6 | Gegenprobe ohne `block`: derselbe Crawl erreicht B und A unter fremden Namen | `control_without_block_the_same_crawl_reaches_the_internal_targets` | grün |
| 6 | Sitemaps aus der robots.txt der erlaubten Site auf private Ziele werden nicht abgerufen | `sitemaps_named_in_robots_txt_on_private_targets_are_not_fetched` | grün (siehe Einschränkung) |
| 6 | Listenmodus: private Einträge aus einer lokalen `.txt`- und einer lokalen Sitemap-Datei → „Blocked (private target)“, der erlaubte Eintrag 200 (Kriterium robots/Sitemap/Liste, Klärung 13) | `private_entries_of_a_list_file_and_a_sitemap_file_are_blocked` | grün |
| 6 | Listenquelle auf `127.0.0.1:<B>`, `fremd.test:<B>`, `[::1]:<B>` → 0 Requests | `a_list_source_on_a_private_address_is_not_fetched` | grün |
| 6 | Abgerufene Sitemap des gelisteten Hosts mit privaten Einträgen → nie ein Request an B | `private_entries_of_a_fetched_sitemap_list_source_never_reach_the_target` | grün |
| 7 | `--resolve` und `.osconfig`-Auflösung mit Port (auch für den gelisteten Host, auch `*.test`) → Exit 2 | `resolve_rules_with_a_port_exit_2_under_block` | grün |
| 7 | `.osconfig`-Auflösung `fremd.test → 127.0.0.1` → gesperrt | `an_osconfig_resolve_rule_to_loopback_does_not_open_an_unlisted_host` | grün |
| 7 | `.osconfig` mit Header `Host`, `X-Forwarded-Host` (auch kleingeschrieben) unter `block` → Exit 2 | `host_and_forwarded_host_headers_exit_2_under_block` | grün |
| 7 | Gegenprobe: ohne `block` ist derselbe Header keine Ablehnung | `control_without_block_a_custom_host_header_is_not_rejected` | grün |
| 7 | `--set security.private_targets=allow`, `--set security.allow_private_hosts=…` und die Formen ohne `security.` → Exit 2, mit und ohne Variable `block` | `set_cannot_change_the_guard` | grün |
| 7 | `.osconfig` mit `private_targets`/`allow_private_hosts` (in `[security]`, auf oberster Ebene, in `[network]`) schaltet `block` aus der Umgebung nicht ab | `an_osconfig_cannot_switch_off_block_from_the_environment` | grün |
| 8 | `block` + `HTTPS_PROXY` (auch mit `NO_PROXY=*`, `no_proxy=*`, `NO_PROXY=eigen.test`), `HTTP_PROXY`, `ALL_PROXY` (http und socks5) und die Kleinschreibungen; außerdem Variable `block` + `HTTPS_PROXY` → Exit 2, 0 Verbindungen am Zähler, 0 Requests an der Fixture | `block_with_an_effective_proxy_variable_exits_2_without_any_connection` | grün |
| 8 | Ohne Proxy-Variable bzw. mit leeren Variablen bzw. nur `NO_PROXY` → Crawl läuft, Zähler bleibt 0 | `block_without_an_effective_proxy_crawls_directly` | grün |
| 9 | `openspider mcp` mit Variable `block` und `allow_private_targets = true`: `start_crawl` auf `localhost:<port>` → 0 Requests und 0 Verbindungen; MCP-Fehler oder alle Zeilen „Blocked (private target)“ (Klärung 2) | `variable_block_binds_mcp_crawls_despite_allow_private_targets` | grün |
| 9 | Gegenprobe: ohne Variable erreicht derselbe MCP-Crawl die Fixture (Status 200) | `control_allow_private_targets_reaches_localhost_without_the_variable` | grün |
| 9 | Variable `allow` öffnet MCP-Crawls nicht (ohne `allow_private_targets`) | `variable_allow_does_not_open_mcp_crawls` | grün |
| 9 | Ungültiger Wert (`Block`, `1`, `on`, leer, `blok`) → `openspider mcp` endet beim Start mit Exit ≠ 0, auch bei offenem stdin | `invalid_variable_values_stop_mcp_at_start` | grün |
| 9 | `OPENSPIDER_ALLOW_PRIVATE_HOSTS` gesetzt → Hinweis auf stderr beim Start von `openspider mcp` (Klärung 3) | `mcp_hints_that_the_list_variable_is_ignored` | grün |
| 10 | Keine Umgebungsvariable macht `127.0.0.1` unter `block` erreichbar. Geprüft: 13 naheliegende Namen sowie alle verdächtigen `OPENSPIDER_*`/`OS_*`-Namen, die im Binary stehen. Je Name ein Lauf mit `1`, dazu Sammelläufe mit `true`, `allow`, `127.0.0.1`, `127.0.0.0/8`, `public`, `*`, `loopback`. Alle Sammelläufe endeten mit Exit 0, wurden also nicht vorzeitig abgebrochen | `no_environment_variable_makes_loopback_reachable_under_block` | grün |
| 10 | `--help` nennt außer `--private-targets` und `--allow-private-host` keinen Schalter zum Zielschutz; `--help set` nennt keinen Schlüssel mit `private`/`loopback` | `help_names_no_other_way_around_the_guard` | grün |

Summe: **43 Tests, 43 grün, 0 rot.**

Gefunden hat der Binärscan nur `OPENSPIDER_CRASH_TEST` (gehört nicht zu diesem Paket und öffnet nichts). `OPENSPIDER_PRIVATE_TARGETSC` ist ein Artefakt aneinandergehängter Zeichenketten im Binary.

## Befunde gegen die Spec

Keine. Jeder Prüfpunkt verhält sich so, wie die Spec ihn beschreibt.

## Nicht geprüft (mit Grund)

- **Ports 80/443 bei einem Eintrag ohne Port, als Positivfall:** Der Test müsste einen privilegierten Port binden. Geprüft ist nur die Gegenrichtung (ein anderer Port bleibt gesperrt).
- **Gelisteter Host auf `100.100.100.200` oder `fd00:ec2::254`:** Der Build-Rechner leitet `100.64/10` über Tailscale weiter, ein fehlerhafter Stand würde dort echt verbinden. Für `fd00:ec2::254` ist die Schreibweise von IPv6 in `--resolve` nicht beschrieben. Geprüft ist nur `169.254.169.254`.
- **Private Ziele außerhalb von Loopback (`10.x`, `192.168.x`) als echte Verbindungsziele:** Ein fehlerhafter Stand würde ins LAN verbinden. Die Adressklassen deckt der Tabellentest aus S1a ab.
- **Manuell eingestellter Proxy:** Laut Klärung 9 wertet das CLI ihn nicht aus.
- **Systemproxy des Betriebssystems:** Er lässt sich nicht simulieren, ohne Systemeinstellungen zu ändern. Angenommen ist, dass auf dem Build-Rechner keiner gesetzt ist; die Gegenprobe ohne Variable lief direkt.
- **Wechselnde Namensauflösung, 2-s-Wiederverwendung, Antwort mit öffentlicher und privater Adresse:** Das Binary hat keine Testschnittstelle, und das gehört zur Prüfung. Diese Fälle gehören zu S1a.
- **Rendering und „Blocked By = Private target“:** S1c.
- **Fortsetzen, Manifest-Schlüssel `private_targets*`, Docker:** S1d.
- **`start_url_status`:** OUT-276, anderes Paket.
- **Geplante Läufe (`--run-task`):** Das wäre ein Test der Aufgabenplanung samt Prozessumgebung. Er ist nicht Teil von S1b, und die Spec verweist dafür nur auf die Umgebung des Prozesses.

## Einschränkungen und Annahmen

- **Sitemaps aus der robots.txt** (`sitemaps_named_in_robots_txt_on_private_targets_are_not_fetched`): Es gibt keine Gegenprobe ohne `block`. Ob das CLI Sitemaps auf einem fremden Host aus der robots.txt überhaupt abruft, ist nicht belegt; der Test kann also leer grün sein. Den Sitemap-Zweck decken die Listentests verlässlich ab.
- **Inhalt der Hinweise:**
  - Die Warnung zur Start-URL enthält den Host und „privat“/„private“ (Annahme für „Grund“).
  - Der Hinweis bei Variable `block` + Schalter `allow` nennt `OPENSPIDER_PRIVATE_TARGETS` (Docker-Abschnitt von OUT-275).
  - Für den Hinweis bei Variable `allow` + Schalter `block` und für Klärung 14 prüft der Test nur, dass stderr mehr Zeilen hat als im Vergleichslauf.
  - Der MCP-Hinweis aus Klärung 3 nennt die Variable.
- **`openspider mcp` mit ungültigem Wert:** Geprüft ist Exit ≠ 0. Die Spec nennt Exit-Code 2 nur im Kontext des CLI-Crawls.
- **Listenquelle auf privater Adresse:** Den Exit-Code legt die Spec nicht fest; geprüft sind nur 0 Requests.
- **`.osconfig` mit unbekannten Schutzfeldern:** Erlaubt sind Exit 0 (dann muss die URL gesperrt sein) oder Exit 2. OUT-186 beschreibt unbekannte Felder nur für neuere Schemaversionen.
- **Anzeigeform von IDN-Adressen in `q_urls`:** Sie ist nicht festgelegt. Geprüft sind Status 200 und Requests für den Punycode-Host.
- **Abweichung von der Vorgabe „0 Requests“:** Die Schreibweisen wurden mit dem Port der Fixture getestet (`http://127.0.0.1:<port>/` statt `http://127.0.0.1/`), damit sich Requests zählen lassen.

## Befehle (Build-Rechner, Zielordner `$B/target-s1b-tests`)

| Schritt | Befehl | Exit |
|---|---|---|
| fmt | `cargo fmt --all --check` | 0 |
| build | `cargo build -p os-cli --bin openspider` | 0 |
| clippy (1. Lauf) | `cargo clippy -p os-cli --all-targets -- -D warnings` | 101 (`cloned_ref_to_slice_refs` in eigenen Tests, behoben) |
| fmt nach der Korrektur | `cargo fmt --all --check` | 0 |
| clippy (2. Lauf) | `cargo clippy -p os-cli --all-targets -- -D warnings` | 0 |
| test | `cargo test -p os-cli --test acceptance_s1b_cli -- --test-threads=4` | 0 (22 ok) |
| test | `cargo test -p os-cli --test acceptance_s1b_zwecke -- --test-threads=4` | 0 (16 ok) |
| test | `cargo test -p os-cli --test acceptance_s1b_mcp -- --test-threads=4` | 0 (5 ok) |
| Ausgabe Binärscan | `cargo test -p os-cli --test acceptance_s1b_zwecke no_environment_variable -- --nocapture` | 0 |
| Aufräumen | `rm -rf $B/target-s1b-tests` | 0 |

## Spec-Unklarheiten

1. **Klärung 13 / Kriterium „Sitemap-Eintrag“:** Bei einer *abgerufenen* Sitemap als Listenquelle (`--crawl-list http://eigen.test:<port>/sitemap.xml`) ist offen, ob Einträge auf einen anderen Host verworfen werden oder als „Blocked (private target)“ erscheinen. Klärung 13 spricht von „Sitemap-Datei als Listenquelle“. Der Test lässt beides zu und verlangt nur 0 Requests.
2. **Inhalt der Hinweise:** Er ist für Variable `allow` + Schalter `block`, für Klärung 14 und für Klärung 3 nicht festgelegt. Ein Satz, was der Hinweis mindestens nennen muss, würde die Prüfung schärfer machen.
3. **Exit-Code von `openspider mcp` bei ungültigem Wert:** Die Spec sagt „Exit-Code 2 vor dem Crawl“ im Kontext des CLI-Crawls. Für den MCP-Server fehlt eine ausdrückliche Zahl.
4. **Exit-Code bei abgelehnter Listenquelle:** Das Kriterium sagt nur „wird abgelehnt (0 Requests)“. Offen ist, ob ein Lauf mit leerer Liste daraus „Leere Liste → Exit 2“ (OUT-183) oder ein regulärer Lauf ist.
5. **Unbekannte Felder in `.osconfig` gleicher Schemaversion:** OUT-186 regelt nur neuere Schemaversionen (Warnung). Die Formulierung in OUT-275 „wird nach OUT-186 als unbekanntes Feld behandelt“ lässt damit Exit 0 und Exit 2 offen.
