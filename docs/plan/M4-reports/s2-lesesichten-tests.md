# S2 – Unabhängige Abnahmetests: Lesesichten für Quelltext und Antwort-Header (OUT-276)

Zweig `paket/s2-lesesichten-tests` (ab `d9c13a7b`). Testagent ohne Kenntnis des Bau-Zweigs. Grundlage: OUT-276
sowie die Verweise in OUT-233/OUT-234 (`docs/spec/06-output-ops.md`).

Dateien (alle mit `// acceptance: independent`, jeder Test `// spec: OUT-276`):

- `crates/os-cli/tests/acceptance_s2_read_views.rs`: 18 Tests. Gecrawlt wird über das CLI-Binary (`--crawl`, `--crawl-list`,
  `--resolve`, `--set`). Der Test zur Basic-Anmeldung crawlt über `os_engine::testing::crawl_dir_with`, mit
  `MemorySecretStore` in den `EngineDeps`.
- `crates/os-store/tests/acceptance_s2_page_html_bodies.rs`: 2 Tests. Sie dekomprimieren mit dem Crate `zstd`, das nur
  `os-store` als Abhängigkeit hat. Der Crawl läuft über die Binaries `openspider` und `os-testsite`.
- Fixture `tests/fixtures/acc-s2-read-views/` (neu, nur `scenario.toml` und statische Dateien, keine Codeänderung am
  Fixture-Server).

Gelesen wird wie von einem fremden Leser: eine eigene SQLite-Verbindung (`file:<pfad>?mode=ro` bzw. `SQLITE_OPEN_READ_ONLY`)
ohne Kollationen und Funktionen. Abgefragt werden nur die `q_`-Sichten sowie `sqlite_master`/`pragma_table_info`, um die
Sichten aufzuzählen. Interne Tabellen und Rust-Schnittstellen, die erst das Paket einführt, werden nicht benutzt.

## Akzeptanzkriterium → Test → Stand heute (ohne Umsetzung)

| Akzeptanzkriterium (OUT-276) | Test | heute |
|---|---|---|
| Je abgerufene HTML-Antwort genau eine Zeile in `q_page_html`, keine Zeile ohne HTML-Antwort, `address` wie in `q_urls` | `every_fetched_html_response_has_exactly_one_q_page_html_row` | rot: `no such table: q_page_html` |
| Dekomprimierter `body` byte-gleich mit der Fixture, auch bei `gzip`/`br` (alle Seiten inkl. 512 KiB) | `every_body_decompresses_alone_to_the_unchanged_fixture_bytes_also_for_gzip_and_br` (os-store) | rot: `no such table` |
| `body_bytes` = unkomprimierte Länge; `compression` ∈ {`zstd`,`none`}; `none` byte-gleich; `typeof(body)='blob'` | `bodies_have_the_fixture_size_and_new_zstd_frames_name_it_in_the_header` | rot: `no such table` |
| zstd-Frame-Kopf ohne zstd-Bibliothek: Kennzahl, genau ein Frame (Blockkette endet am BLOB-Ende), keine Wörterbuch-Kennung, Inhaltsgröße vorhanden und gleich `body_bytes` | dto. (Helfer `zstd_frame`) sowie in den Tests zu leerem Body und Abschneiden | rot: `no such table` |
| `body_bytes` auch für leeren Body gesetzt (`0`) | `an_empty_html_body_has_a_row_with_body_bytes_zero` | rot: `no such table` |
| Jeder `body` einzeln und ohne Wörterbuch mit der Projektbibliothek dekomprimierbar | os-store-Test oben (`zstd::stream::decode_all` je Zeile) | rot: `no such table` |
| `encoding`: UTF-8 über Header → `UTF-8`; `ISO-8859-1` über Header → `windows-1252`; nur Meta-Tag (`iso-8859-2`) → `ISO-8859-2`; ohne Angabe → gültiger WHATWG-Name; nie `NULL` | `encoding_is_the_whatwg_name_and_never_null` | rot: `no such table` |
| Seite über „Max. Seitengröße“: `truncated = 1`, `body_bytes` = gespeicherte Länge (< 512 KiB), übrige Zeilen `0` | `a_page_over_max_page_size_is_truncated_and_all_other_rows_are_not` | rot: `no such table` |
| dto., gespeicherter Body ist der Anfang der Seite, übrige Seiten bleiben byte-gleich | `a_truncated_body_is_the_start_of_the_page_with_body_bytes_equal_to_the_stored_length` (os-store) | rot: `no such table` |
| Header kleingeschrieben; zwei `link`-Zeilen in Antwortreihenfolge (absichtlich nicht alphabetisch); je eine Zeile `x-robots-tag`, `content-type`, `content-encoding`, `last-modified`, `cache-control`, `vary`, `etag` mit Wert; `position` je URL eindeutig; keine Request-Header; `url_id`/`address` wie `q_urls` | `response_headers_have_lowercase_names_and_link_rows_keep_the_response_order` | rot: `no such table: q_response_headers` |
| `location` an `/chain/a` und `/chain/b` | `a_redirect_chain_is_followed_through_redirect_url_equal_to_address` | rot: `no such table: q_response_headers` |
| `set-cookie`/`set-cookie2` fehlen; jeder Name der festen Liste genau einmal mit `<redacted>`; `etag` mit Wert; Testgeheimnisse in keiner Textspalte einer `q_`-Sicht | `set_cookie_rows_are_omitted_and_secret_headers_are_redacted` | rot: `no such table` |
| Crawl mit Basic-Anmeldung aus dem Schlüsselspeicher: Passwort, Base64-Token und Cookie-Geheimnisse in keiner Textspalte; der gesendete `Authorization`-Request-Header erscheint nicht als Antwort-Header | `basic_credentials_from_the_secret_store_and_cookie_secrets_never_appear_in_q_views` | rot: `no such table` (Vorbedingung „Anmeldung gesendet“ ist erfüllt) |
| Testgeheimnisse in keinem dekomprimierten Body | os-store-Test „every_body…“ | rot: `no such table` |
| Manifest `html_stored = 1`, `response_headers_stored = 1`; `start_url_status_code`/`start_url_status` = `200`/`OK` und gleich der Startzeile in `q_urls` | `manifest_names_both_switches_and_the_start_url_status` | rot: Schlüssel `html_stored` fehlt |
| Start-URL anders geschrieben (`http://SITE.test:80/`) → Werte der Startzeile | `start_url_status_matches_the_start_row_even_if_the_start_url_was_written_differently` | rot: Schlüssel fehlt |
| robots.txt sperrt die Start-URL → `0`/„Blocked by Robots.txt“, gleich der Startzeile | `a_start_url_blocked_by_robots_txt_has_status_0_blocked_by_robots_txt` | rot: Schlüssel fehlt |
| Start-URL nicht erreichbar → `0` und Statustext der Zeile (nicht leer) | `an_unreachable_start_url_has_status_0_and_the_status_text_of_its_row` | rot: Schlüssel fehlt |
| Listenmodus → beide Schlüssel vorhanden und `NULL` | `in_list_mode_both_start_url_keys_are_null` | rot: Schlüssel fehlt |
| Schalter aus → beide Sichten vorhanden und leer, `html_stored = 0`, `response_headers_stored = 0` | `with_both_switches_off_the_views_exist_and_are_empty` | rot: `q_page_html fehlt` |
| Kette `/chain/a` → `/chain/b` → `/chain/c.html`: drei Zeilen, `redirect_url` zeichengleich mit `address` des Ziels; `q_page_html` nur für `/chain/c.html`. Zweite Kette mit Nicht-ASCII im Pfad (`/chain/idn-b-ü`) und zuletzt im Host (`bücher.test`, extern) | `a_redirect_chain_is_followed_through_redirect_url_equal_to_address` | rot: s. o. Die Kettenglieder werden heute schon gefunden (auch die IDN-Kette); der Test scheitert erst an `q_response_headers`. |
| Weiterleitung mit HTML-Body (301) und 404-Seite je eine Zeile, `body_bytes` = Länge | `a_redirect_with_an_html_body_and_a_404_page_each_have_a_row` | rot: `no such table` |
| `q_columns` beschreibt jede Spalte jeder `q_`-Sicht (Typ ∈ INTEGER/REAL/TEXT/BLOB, Beschreibung nicht leer); Spalten beider neuen Sichten wie in der Spec; `BLOB` genau für `q_page_html.body` | `q_columns_describes_both_new_views_and_blob_only_for_q_page_html_body` | rot: `q_page_html fehlt` |
| Bisherige sechs Sichten unverändert (Spalten in Reihenfolge als Präfix, Typen in `q_columns`); alle bisherigen Manifest-Schlüssel bleiben, `format`/`read_api_version` | `the_previous_six_views_keep_their_columns_and_types_and_the_manifest_only_grows` | **grün**, begründet: Er prüft den Bestand und muss vor wie nach dem Paket grün sein. |

Ergebnis heute: **19 rot** (17 in os-cli, 2 in os-store), **1 grün**. Alle roten Tests scheitern an der fehlenden Sicht
oder am fehlenden Manifest-Schlüssel. Kein Kompilier-, Fixture- oder Crawlfehler.

### Nicht geprüft

| Kriterium | Grund |
|---|---|
| JavaScript-Rendering mit „Gerendertes HTML speichern“: roher Quelltext ≠ gerendertes DOM | braucht Chromium und eine Rendering-Fixture; im CLI-Testlauf nicht vorhanden |
| Python-Beispielleser (`scripts/ci/read_api_smoke.py`), Python-zstd im CI, Lesen während eines laufenden Crawls | Python-Teil des Pakets; ohne Python-Laufzeit in diesen Testzielen nicht prüfbar |
| Frame ohne Inhaltsgröße aus älterer Version im Strom lesen; migrierte Dateien Schema 5/6 (Sichten vorhanden, `body_bytes`/`truncated`/neue Schlüssel `NULL`); nicht migrierte Datei ohne `html_stored` | Die Fixture-Dateien mit Schema 5/6 liefert laut Spec das Paket. Im Baum gibt es nur v1/v2 ohne `q_`-Sichten. |
| Golden-Dateien der sechs Sichten „um neue Zeilen ergänzt“ | Die Goldens pflegt der Bauer. Geprüft wird hier stattdessen der unveränderte Spaltenbestand. |
| Typ-Test der Leseschnittstelle lässt `BLOB` zu | gehört zum bestehenden Test `read_api_views.rs` (darf nicht geändert werden); hier nur über `q_columns` geprüft |
| KI-Abfrage: Schema ohne die beiden Sichten, Abweisung nach AI-102, Mitschnitt des Fixture-Anbieters | KI-Anbieter-Mock und AI-102-Pfad sind ein eigener Aufbau, nicht mit vertretbarem Aufwand |
| `value` ersetzt ungültiges UTF-8 | Der Fixture-Server schreibt Header-Werte nur als gültiges UTF-8, also ohne Codeänderung am Server nicht erzeugbar |
| Header-Reihenfolge zwischen verschiedenen Namen | laut Spec bewusst nicht festgelegt |

## Annahmen über Fixture und Aufruf (bitte beim Zusammenführen prüfen)

1. **Adressen:** Für ASCII-URLs ist `q_urls.address` die normalisierte Form `http://site.test/<pfad>` (Startzeile
   `http://site.test/`, `http://blocked.test/`, `http://down.test/`). IDN-Adressen werden nicht wörtlich gesucht, sondern über
   `redirect_url` → `address` verfolgt.
2. **HTML-Antwort** heißt: `content_type` beginnt mit `text/html`, und es gilt `crawled = 1 AND status_code > 0`. Die
   Fixture-Antworten sind darauf zugeschnitten: Weiterleitungen ohne Body haben keinen `Content-Type`, und unbekannte Pfade
   liefern `text/plain`.
3. **Leerer HTML-Body** (`/empty.html`, `Content-Type: text/html`) bekommt eine Zeile mit `body_bytes = 0`. So lese ich
   „auch für einen leeren Body (`0`)“.
4. **Abschneiden:** `limits.max_page_kb=64` bei einer 512-KiB-Seite. Geprüft wird nur `0 < body_bytes < 524288`, nicht die
   genaue Grenze, weil CRAWL-075 einen Lesepuffer erlaubt.
5. **`location`-Wert** ist der rohe Header-Wert (`/chain/b`, `/chain/c.html`), nicht die aufgelöste URL. Grundlage ist „Alle
   anderen Header stehen mit ihrem Wert in der Sicht“.
6. **Nicht erreichbare Start-URL:** `--resolve *.test=127.0.0.1:<geschlossener Port>`. Die Crawl-Datei bleibt erhalten
   (heute: Zustand `Failed`); der Exit-Code wird nicht geprüft.
7. **Fixture-Pfad:** Beide Dateien leiten den Fixture-Ordner aus dem eigenen `CARGO_MANIFEST_DIR` ab. Die Testsite starten sie
   mit `TestSite::start_dir_with` bzw. `crawl_dir_with`. Grund: Im geteilten Zielverzeichnis des Build-Rechners zeigte
   `os_testsite::fixtures_root()` auf den Arbeitsbaum eines anderen Pakets (`wt/s2`), dort fehlt die Fixture.
8. **os-store-Test** braucht die Binaries `openspider` und `os-testsite` im selben Zielverzeichnis (Vorbild:
   `crates/os-mcp/tests/m2_process.rs`). Ein Workspace-Lauf baut beide. Bei einem Einzellauf vorher
   `cargo build -p os-cli --bin openspider -p os-testsite --bin os-testsite`, sonst bricht der Test mit genau diesem Hinweis ab.
9. **Rohe SQLite-Verbindung in os-cli:** Der Typ kommt über die bestehende Re-Export-Stelle
   `os_store::ai::suggestions::Connection` (= `rusqlite::Connection`), weil `os-cli` `rusqlite` nicht direkt als Abhängigkeit
   hat. Geöffnet wird ohne OpenSpider-Code mit `Connection::open("file:…?mode=ro")`.
10. **Basic-Anmeldung** läuft über `os_engine::testing`, weil der prozessweite Speicher-Schlüsselbund eines CLI-Kindprozesses
    von außen nicht befüllbar ist. Durchsucht werden Passwort und Base64-Token, **nicht** der Benutzername. Ein
    Benutzername in `q_config.osconfig` wäre nach OUT-234 zulässig (siehe Unklarheit 2).

## Befehle (Build-Rechner, Baum per rsync, Sperre `heavy.lock`)

| Schritt | Befehl | Exit |
|---|---|---|
| fmt | `cargo fmt --all --check` | 0 |
| Binaries | `cargo build -p os-cli --bin openspider -p os-testsite --bin os-testsite` | 0 |
| clippy | `cargo clippy -p os-store --all-targets -- -D warnings` | 0 (erster Lauf 101: `type_complexity` in der eigenen Datei, behoben) |
| clippy | `cargo clippy -p os-cli --all-targets -- -D warnings` | 0 |
| test | `cargo test -p os-store --test acceptance_s2_page_html_bodies` | 101 (0 grün, 2 rot: `no such table: q_page_html`) |
| test | `cargo test -p os-cli --test acceptance_s2_read_views` | 101 (1 grün, 17 rot, alle wegen fehlender Sicht oder fehlendem Schlüssel) |

## Spec-Unklarheiten

1. **Rückfallwert ohne Zeichensatzangabe:** Die Spec verlangt „im Test als fester Wert geprüft“, nennt den Wert aber nicht.
   Geprüft wird nur „gültiger WHATWG-Name, nie `NULL`“. Der Wert sollte in OUT-276 stehen (z. B. `windows-1252` oder `UTF-8`).
2. **„Anmeldedaten“** in der Geheimnis-Suche: Ist der Benutzername gemeint? Er steht als Teil der Konfiguration
   (`auth.basic.username`) möglicherweise in `q_config.osconfig`. Getestet sind nur Passwort und Token.
3. **Spaltenreihenfolge der neuen Sichten** ist nicht ausdrücklich festgelegt. Geprüft wird die Spaltenmenge, nicht die
   Reihenfolge.
4. **Leerer HTML-Body:** Ob eine `text/html`-Antwort mit 0 Byte als „Antwort mit HTML-Inhalt“ zählt, sagt nur die
   Nebenbemerkung „auch für einen leeren Body (`0`)“. Der Test nimmt das an (Annahme 3).
5. **`q_columns`-Beschreibung von `type`** nennt bisher „INTEGER, REAL oder TEXT“. Mit `BLOB` müsste sie ergänzt werden. Die
   Tests prüfen Beschreibungen nur auf „nicht leer“.
