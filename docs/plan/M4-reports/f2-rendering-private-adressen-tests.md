# F2 – Unabhängige Abnahmetests: Rendering von Seiten auf privaten Adressen

Zweig `fix/rendering-private-adressen-tests`, Testagent (nur Spec). Grundlage: `docs/spec/01-crawl.md` CRAWL-078 (Absatz „Seiten auf privaten Adressen“, Nachtrag 14.12.2026, und die drei letzten Akzeptanzkriterien), CRAWL-083, `docs/spec/06-output-ops.md` OUT-275 Klärung 15.

- Tests: `crates/os-engine/tests/acceptance_f2_rendering_private.rs` (7 Tests, `// acceptance: independent`, je `// spec: CRAWL-078`, der robots-Test zusätzlich `CRAWL-083`)
- Fixture: `tests/fixtures/acceptance-f2-render-private/` (eigene Dateien, `os-testsite`)
- Alle Hosts liegen unter `.test` und zeigen auf 127.0.0.1 (Engine: `network.resolve` ohne Port, Browser: `--host-resolver-rules`). Keine Verbindung nach außen, kein privates Netz außer Loopback.

## Ergebnis

| Spec-Aussage | Test | Ergebnis |
|---|---|---|
| CRAWL-078 Krit. „Loopback-Hostname, externes Skript, Stylesheet, `fetch()` je vom selben Ursprung, anderem Port, zweitem Hostnamen: Browser stellt jede Anfrage, Skript ändert DOM, Ergebnis enthält die Änderung“ | `loopback_page_browser_loads_script_stylesheet_and_fetch_from_all_three_origins` | grün (9 von 9 Browser-Anfragen, alle 11 Marken im gerenderten Titel) |
| CRAWL-078 „gleicher User-Agent, Header, Cookies im Browser“ – für eine Loopback-Seite | `loopback_page_browser_requests_keep_user_agent_headers_and_cookies` | grün |
| CRAWL-078 / CRAWL-083 „robots.txt gilt für Browser-Ressourcen; gesperrte werden nicht geladen und als blockiert gemeldet“ – für eine Loopback-Seite | `loopback_page_robots_txt_still_blocks_browser_resources` | grün (0 Anfragen, Eintrag `reason = robots`) |
| CRAWL-078 „`/csr.html`: Titel und Links aus dem Skript im JS-Modus, nicht im Textmodus“ – für eine Loopback-Seite | `loopback_page_title_heading_and_link_come_from_script_only_in_js_mode` | grün |
| CRAWL-078 „keine URL zweimal, wenn die Engine die Antwort hat“ – nur beobachtet | `loopback_page_main_document_fetch_count_is_reported` | läuft, keine Prüfung der Zahl (siehe unten) |
| CRAWL-078 Krit. „öffentliche Seite: `fetch()` und eingefügtes `<img>` an Loopback → 0 Anfragen, Seite trotzdem gerendert“ | `public_page_script_reaches_no_loopback_target_and_page_is_still_rendered` (Renderer-Ebene) | grün (0 Anfragen, Skript lief, Hauptdokument 0-mal abgerufen) |
| CRAWL-078 Krit. „gemischter Crawl, beide Richtungen, Test nennt den Umfang“ | `mixed_pages_follow_the_address_of_each_page_in_one_browser_session` (Renderer-Ebene) | grün; beobachteter Umfang **je Seite** (Loopback → öffentlich → Loopback in einer Browser-Sitzung) |
| OUT-275 Klärung 15 (mit `--private-targets block`) | – | entfällt: Schalter gibt es in diesem Zweig nicht (siehe unten) |

7 Tests, 7 grün, 0 rot. Alle 7 liefen wirklich mit echtem Chrome (6 davon mit Browser; der Textmodus-Teil des CSR-Tests braucht keinen): `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome` (Quelle „System“) auf dem Build-Rechner. Fehlt Chromium, wird jeder Browser-Test mit „CHROMIUM FEHLT – … NICHT gelaufen“ rot; nichts wird übersprungen.

## Wie Browser-Anfragen von Engine-Abrufen getrennt werden

`page.html` setzt die Adressen von drei Skripten, drei Stylesheets und drei `fetch()`-Zielen unter `/dyn/` erst zur Laufzeit aus Teilen zusammen (`location.hostname`, `location.port`, `'{{PORT2}}'`, `['beta','test'].join('.')`) und entfernt die eingefügten `<script>`/`<link>` nach dem Laden wieder. Diese Adressen stehen weder im Roh-HTML noch als Link im gerenderten DOM; die Engine kann sie nicht kennen. Jede Anfrage an `/dyn/…` stammt deshalb vom Browser. Der Port wird über den `Host`-Header der Anfrage geprüft (`alpha.test:<port>`, `alpha.test:<port2>`, `beta.test:<port>`). Dass der Inhalt ankam und lief, zeigt die Wirkung: jede Datei setzt eine Marke, die Stylesheets werden per `getComputedStyle` geprüft, die `fetch()`-Antwort wird als Marke übernommen; der gerenderte Titel (`urls.title_1`) ist die sortierte Markenliste.

Die Cookie-Prüfung nutzt eine Weiterleitung `/start` → `/page.html` mit `Set-Cookie`. Diese Antwort sieht nur die Engine; trägt eine `/dyn/`-Anfrage des Browsers das Cookie, stammt es aus der Cookie-Verwaltung der Engine.

## Beobachtete Zahl der Abrufe des Hauptdokuments

Seite auf Loopback (`alpha.test` → 127.0.0.1), JS-Modus: **`/page.html` 2 GET-Abrufe** (Abruf 1 Engine, Abruf 2 auf eigener Verbindung; beide mit konfiguriertem User-Agent und dem Cookie der Engine, ohne `Sec-Fetch-Mode`), ebenso **`/from-js.html` 2 Abrufe**. Bei der als öffentlich geltenden Seite (Renderer-Ebene) wurde das Hauptdokument **0-mal** vom Server geholt (Antwort der Engine wiederverwendet).

## Rote Tests

Keine.

## Nicht prüfbare Fälle

1. **Öffentliche Seite und gemischter Crawl über die Engine.** Ohne Verbindung nach außen gibt es keine Seite auf einer öffentlichen Adresse. Die Engine hat keine Testschnittstelle, die eine Loopback-Seite für das Rendering als öffentlich einstuft: die Einstufung „gilt im Test als öffentlich“ (`os_fetch::guard::TestNetwork`) wirkt nur im Zielschutz (OUT-275), nicht bei der Bestimmung der Seitenadresse für das Rendering. Geprüft wurde deshalb eine Ebene tiefer am Renderer (`os_render::Renderer::render` mit eingespieltem Hauptdokument und `RenderOpts::main_response_address = 203.0.113.7`). Das deckt ab, wie der Browser eine Seite mit öffentlicher Adresse behandelt und dass die Entscheidung je Seite fällt; **nicht** abgedeckt ist, dass die Engine bei einer echten öffentlichen Seite diese Adresse auch tatsächlich übergibt.
2. **Gemischter Crawl, Umfang „je Crawl“ oder „je Seite“ in der Engine:** aus demselben Grund nicht prüfbar; der Renderer entscheidet beobachtbar je Seite.
3. **OUT-275 Klärung 15:** `--private-targets` gibt es im CLI dieses Zweigs nicht (Suche in `crates/os-cli/src`: kein Treffer; der Zweig basiert auf `main`, die CLI-Teile von S1 liegen in `int/server-2`). Fall weggelassen.

Nicht geprüft (Aufwand): Auth-Daten und Proxy im Browser für Loopback-Seiten, Neustart abgestürzter Tabs, deaktivierte Service Worker usw. – diese Kriterien nennt der Nachtrag nicht.

## Suche nach einem Schalter, der die Abschottung für öffentliche Seiten aufhebt

Ergebnis: **kein solcher Schalter, keine Umgebungsvariable, kein Konfigurationsschlüssel gefunden.**

- Chromium-Startargumente (`crates/os-render/src/browser.rs`): nur `disable-notifications`, `disable-background-networking`, `disable-features=ServiceWorker,PushMessaging,Geolocation`, im Schutzmodus `disable-quic`/WebRTC/`disable-extensions`, `accept-lang`, Headless, `no-sandbox` (nur Option), Proxy-Argumente und `host-resolver-rules`. Keine Treffer im Produktivcode für `PrivateNetwork`, `LocalNetwork`, `InsecurePrivate`, `disable-web-security`, `enable-features`, `AddressSpace`. Es gibt keinen Weg, eigene Browser-Argumente zu übergeben (`extra_args`/`chrome_args` o. Ä.: kein Treffer).
- Umgebungsvariablen: alle `OPENSPIDER_*`-Namen im Code durchgesehen; keine betrifft die Abschottung. Am nächsten liegen `OPENSPIDER_CHROMIUM` bzw. `rendering.chromium_path` (anderes Browser-Programm) – das ist kein Schalter für die Abschottung, ein beliebiges eigenes Programm kann aber naturgemäß alles.
- `RenderingConfig` hat die Schlüssel `mode`, `ajax_timeout_s`, `js_error_reporting`, `viewport`, `screenshots`, `tabs`, `restart_after_pages`, `restart_memory_mb`, `page_timeout_s`, `chromium_path`; keiner betrifft Adressräume.
- Indirekt beeinflussbar ist die Einstufung über eigene Host-Auflösungen (CRAWL-123): Löst eine Regel einen Hostnamen auf eine private Adresse auf, gilt die Seite als privat. Das hebt die Abschottung für öffentliche Seiten nicht auf (die Seite liegt dann tatsächlich auf der privaten Adresse), ist aber eine Stelle, die der Orchestrator kennen sollte.

## Spec-Unklarheiten

1. **Antwort-Wiederverwendung bei privaten Seiten.** Das Kriterium „Der Browser lädt keine URL zweimal von der Website, wenn die Engine die Antwort bereits hat“ steht unverändert neben dem Nachtrag. Beobachtet: 2 Abrufe des Hauptdokuments je Loopback-Seite. Ob das nach dem Nachtrag zulässig ist (Ausnahme für nicht öffentliche Adressen) oder das Hauptdokument weiter genau einmal geholt werden muss, sagt die Spec nicht. Entscheidung nötig; danach ist das Kriterium entweder um eine Ausnahme zu ergänzen oder der beobachtende Test in eine Prüfung umzuwandeln.
2. **Adresse unbekannt:** Was gilt für eine Seite, deren Adresse sich nicht bestimmen lässt (Namensauflösung schlägt fehl, Antwort kam trotzdem)? Die Spec nennt nur „öffentlich“ und „nicht öffentlich“.
3. **Manueller Proxy:** Beim Lesen der Schnittstelle fiel auf, dass das Laden durch den Browser bei manuellem Proxy nicht gilt. Die Spec sagt zu Seiten auf privaten Adressen hinter einem Proxy nichts (dort kennt OpenSpider die Adresse ohnehin nicht). Nicht getestet.
4. **Umfang „je Seite“ in der Engine nicht nachweisbar** ohne eine Testschnittstelle „diese Loopback-Adresse gilt für das Rendering als öffentlich“, analog zur Testschnittstelle von OUT-275. Vorschlag: die Spec nennt für CRAWL-078 eine solche Einstufung als Teil der Testfixture.

## Befehle und Exit-Codes (Build-Rechner, eigenes Zielverzeichnis `target-f2-tests`)

| Schritt | Befehl | Exit |
|---|---|---|
| Format (erster Lauf) | `cargo fmt --all --check` | 1 (nur neue Datei; mit `rustfmt --edition 2021` formatiert und zurückkopiert) |
| Format | `cargo fmt --all --check` | 0 |
| Clippy | `cargo clippy -p os-engine --all-targets -- -D warnings` (unter `heavy.lock`) | 0 |
| Tests | `cargo test -p os-engine --test acceptance_f2_rendering_private -- --nocapture --test-threads=1` (unter `heavy.lock`) | 0 (7 passed, 34 s) |

Das CLI-Binary wurde nicht gebraucht.

## Was ich vom Bauer gesehen habe

- `git log` des Zweigs (drei Commit-Titel, darunter „engine: Adresse der Seite an den Renderer übergeben“) und `git diff main --stat` (Dateinamen und Zeilenzahlen, auch der Bauer-Tests und Fixture-Dateinamen `intra.html`, `page.html`, `public.html`, `public/start.html`, `scenario.toml`). Inhalte seiner Test- und Fixture-Dateien und seinen Bericht habe ich nicht geöffnet.
- Bei einer `grep`-Suche nach dem Chromium-Suchmuster erschienen je eine Zeile aus `crates/os-render/tests/render_private_address.rs` und `crates/os-engine/tests/render_private_address.rs` (der Text der `expect`-Meldung).
- Den Produktiv-Diff unter `src/` habe ich gelesen, um die Schnittstelle (`RenderOpts::main_response_address`) zu finden; darin stehen auch zwei Unit-Tests des Bauers in `os-render/src/api.rs`. In der älteren Datei `crates/os-engine/tests/render_chromium.rs` sah ich seine Änderung (Erwartung „2 Abrufe“ für das Hauptdokument auf Loopback). Meine Erwartungen stammen trotzdem nur aus der Spec; die Zahl der Abrufe prüfe ich bewusst nicht (Spec-Unklarheit 1).

## Folgeauftrag: Ergänzung „kein Rückschritt“ (15.12.)

Grundlage: Entwurf des Orchestrators zur Ergänzung des Nachtrags in CRAWL-078 („Kein Rückschritt …“) mit sechs Akzeptanzkriterien. Vorher `fix/rendering-private-adressen` (`dd3da4b1`) per `git merge --no-ff` eingezogen.

Neu in `crates/os-engine/tests/acceptance_f2_rendering_private.rs`: 8 Tests (7 im Hauptlauf, 1 im Modul `zeitbudget`), alle über einen vollen Crawl der Engine mit echtem Chrome. Neue Fixture-Dateien: `tests/fixtures/acceptance-f2-render-private/tls-page.html` und `kein-rueckschritt/{erste,zweite,falsch}.html`.

**Wie die Antworten an Engine und Browser getrennt werden:** Ein kleiner HTTP-Server im Test (`ListServer`, nur 127.0.0.1) beantwortet den n-ten Abruf eines Pfades mit der n-ten Antwort einer festen Liste. Der erste Abruf des Hauptdokuments ist der der Engine (Rohabruf vor dem Rendern), jeder weitere der des Browsers. Die Antworten unterscheiden sich im Inhalt; der vom Skript gesetzte Titel im gerenderten Ergebnis (`erste-antwort`, `zweite-antwort`, `falsch-gerendert`) zeigt, welche Antwort gerendert wurde. Jeder Fall prüft als Vorbedingung, dass der Browser das Hauptdokument tatsächlich ein zweites Mal angefragt hat. Für HTTPS dient `os-testsite` (TLS mit eigener Test-CA, die Chrome nicht kennt).

| Kriterium | Test | Ergebnis |
|---|---|---|
| 1 HTTPS auf Loopback, Zertifikat nur vom Abruf akzeptiert (`http.ignore_certificate_errors = true`) | `no_regression_https_page_whose_certificate_only_the_fetch_ignores_is_rendered` | grün (Status 200, Render „ok“, Skript-Titel vorhanden) |
| 1 dasselbe mit einer nur dem Abruf bekannten Test-CA (`extra_root_certs`) | `no_regression_https_page_with_ca_known_only_to_the_fetch_is_rendered` | grün |
| 2 weiterer Abruf 503 | `no_regression_second_fetch_with_status_503_renders_the_engine_response` | grün (2 Abrufe, gerendert `erste-antwort`) |
| 2 weiterer Abruf Weiterleitung 302 → `/falsch.html` | `no_regression_second_fetch_redirecting_renders_the_engine_response` | grün (`/falsch.html` 0-mal abgerufen) |
| 3 weiterer Abruf ohne Antwort (Wartepunkt: Crawl endet, sonst Abbruch) | `no_regression_silent_second_fetch_renders_the_engine_response` | grün (Renderzeit 4 047 ms bei Antwortzeit 6 s, AJAX 1 s) |
| 3 Zeitgrenze „Antwortzeit gilt nur einmal“ | `zeitbudget::silent_second_fetch_costs_the_response_time_only_once` | grün (4 044 ms ≤ 7 000 ms) |
| 4 anderer Medientyp (`application/json`) | `no_regression_second_fetch_with_other_media_type_renders_the_engine_response` | grün |
| 5 Gegenprobe: 200 `text/html`, anderer Inhalt | `same_status_and_media_type_with_other_content_keeps_the_browser_document` | grün (gerendert `zweite-antwort`; `fetch()` an selben Ursprung und an `beta.test` je 1-mal angefragt) |
| 6 öffentliche Seiten unverändert | vorhandene Tests `public_page_script_reaches_no_loopback_target_and_page_is_still_rendered`, `mixed_pages_follow_the_address_of_each_page_in_one_browser_session` | grün (Renderer-Ebene, wie in Runde 1) |
| 6 geschützter Betrieb unverändert | – | **Lücke**: kein `--private-targets` in diesem Zweig, keine Prüfung über die Engine; nicht getestet |

Die sieben Tests aus Runde 1 bleiben grün.

**Grenzen:**
- Kriterium 1: Dass der Browser das Hauptdokument per HTTPS selbst versuchte und am Zertifikat scheiterte, ist am Server nicht sichtbar (nach dem Handshake kam nur der Abruf der Engine an: 1 vollständige Anfrage). Der Test zeigt das geforderte Ergebnis (gerendert, kein Renderfehler), nicht den Weg dorthin.
- Kriterium 3: Gemessen wird die gespeicherte Renderzeit (`render_pages.total_ms`) gegen Antwortzeit (`advanced.response_timeout_s`) + AJAX-Wartezeit. Die AJAX-Wartezeit ist eingerechnet, weil CRAWL-080 den Abbruch einer Seite ebenfalls nach „Antwort-Timeout + AJAX-Timeout“ vorsieht. Beobachtet: rund halbe Antwortzeit (3 s) + AJAX (1 s).

**Unklarheiten der Ergänzung:**
1. „Antwortzeit des Renderings“: Gemeint ist vermutlich `advanced.response_timeout_s` (die Engine reicht diesen Wert an das Rendering weiter); `rendering.page_timeout_s` wäre auch denkbar. Die Spec sollte den Schlüssel nennen.
2. „innerhalb der Antwortzeit des Renderings gerendert“: zählt die AJAX-Wartezeit dazu oder nicht? Mein Zeittest rechnet sie ein (CRAWL-080).
3. „Netzfehler“: Ein Verbindungsabbruch mitten in der Antwort oder eine abgeschnittene Antwort ist nicht genannt (vermutlich Netzfehler). Nicht getestet.
4. Weiterleitung: „anderer Statuscode“ ist eindeutig für 3xx. Offen ist, ob eine Weiterleitung, die der Browser mit Status 200 auf dasselbe Dokument auflöst, als „dasselbe Dokument“ gilt.
5. Bei Rückfall auf die Antwort der Engine: Gilt für Unterressourcen auf privaten Adressen dann wieder die alte Abschottung („wie vor dem Nachtrag“)? So lese ich es; geprüft wird es nicht.

**Befehle und Exit-Codes (Folgeauftrag):**

| Schritt | Befehl | Exit |
|---|---|---|
| Format | `rustfmt --edition 2021 <testdatei>`, dann `cargo fmt --all --check` | 0 |
| erster Versuch (Fehler in meinem Aufruf: Umgebungsvariable nicht aufgeteilt, `lockf` fand `env …` nicht; nichts gebaut) | Clippy, Tests | 1 / 1 / 1 |
| Clippy | `cargo clippy -p os-engine --all-targets -- -D warnings` | 0 |
| Hauptlauf | `cargo test -p os-engine --test acceptance_f2_rendering_private -- --nocapture --test-threads=1 --skip zeitbudget::` | 0 (14 passed, 1 filtered) |
| Zeitbudget | `cargo test -p os-engine --test acceptance_f2_rendering_private -- --nocapture --test-threads=1 zeitbudget::` | 0 (1 passed) |

**Fremde Dateien im Folgeauftrag gelesen:** keine neuen Inhalte. Durch den Merge sah ich die Liste der geänderten Dateien (`git diff --stat`: u. a. `os-render/src/intercept.rs`, `page.rs`, `capture.rs`, Bauer-Tests, Fixture `render-private-address/tls.html`, Bauer-Bericht). Geöffnet habe ich davon keine. Für die Schnittstellen las ich `crates/os-model/src/config/v2.rs` (`ignore_certificate_errors`), `crates/os-model/src/config.rs` (`response_timeout_s`), `crates/os-engine/src/render_glue.rs` (Zeilen zur Herkunft von `response_timeout_ms`), `crates/os-render/src/api.rs`/`trust.rs` (Suche nach Zertifikatsübergabe an den Browser: keine) und `crates/os-fetch/src/client.rs` (`extra_root_certs`, nur per Suche).
