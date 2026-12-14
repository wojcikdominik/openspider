# S1c – unabhängige Abnahmetests (Rendering unter dem Zielschutz)

Testagent, nur aus der Spec (OUT-275 mit Klärungen 1–14, AGENT-020, `docs/plan/serverbetrieb.md` „Teilpakete von S1“).
Zweig `paket/s1c-rendering-tests`, Stand des Bauers bis `8972ef46`.

Testdatei: `crates/os-cli/tests/acceptance_s1c_rendering.rs` (über das Binary `openspider`, Fixtures zur Laufzeit im
Temp-Ordner). Zwei Fixture-Server auf Loopback: A trägt den gelisteten Host `eigen.test:<portA>`, B ist der „zweite
Server“ mit eigenem Request-Log. B wird als wörtliche IP `127.0.0.1:<portB>` (anderer Port) und als nicht gelisteter Name
`fremd.test:<portB>` angesprochen. `--resolve *.test=127.0.0.1`, keine Verbindung nach außen.

## Ergebnis je Prüfpunkt

Lauf auf dem Mac mini, `--test-threads=1`. Chromium lief wirklich: Jeder `requires_chromium_*`-Test meldet
`S1C-CHROMIUM: /Applications/Google Chrome.app/Contents/MacOS/Google Chrome`. Fehlt Chromium, schlagen die Tests fehl,
wie in den bestehenden Rendering-Tests; übersprungen wird nichts.

| Prüfpunkt | Test | Ergebnis |
|---|---|---|
| 1 Rendering unter `block` (Skript/Bild im HTML, Skript/Bild per JS eingefügt, `fetch`; je wörtliche IP und nicht gelisteter Name) | `requires_chromium_block_refuses_browser_requests_to_private_targets` | grün: 0 Requests an B, Seite 200 mit gerendertem Titel, alle 10 Ressourcen mit „Blocked By = Private target“ in der Ressourcenliste, in `q_urls` Status 0 / „Blocked (private target)“ |
| 2 Gegenprobe `allow` (Skripte, Bilder) | `requires_chromium_allow_counterproof_reaches_the_second_server` | grün: B bekommt alle 8 Anfragen, auch die nur vom Browser gestellten |
| 2 Gegenprobe `allow` (`fetch`) | `requires_chromium_allow_counterproof_fetch_reaches_the_second_server` | **rot**, siehe Befund 1 |
| 3 gelisteter zweiter Hostname `fremd.test:<portB>` | `requires_chromium_listed_second_hostname_is_loaded` | grün: alle `fremd.test`-Ressourcen (auch `fetch`) geladen, ohne „Private target“; die wörtliche IP bleibt gesperrt |
| 4 Weiterleitung (302) nachgeladener Ressourcen des gelisteten Hosts auf `fremd.test` bzw. `127.0.0.1` | `requires_chromium_redirected_resources_never_reach_private_targets` | grün: 0 Requests an B; `/w-fetch` und `/w-dyn.js` kamen bei A an, der Browser lief also |
| 5 keine Zählung in den Befunden (CRAWL-083, TECH-102) | `requires_chromium_private_target_resources_are_no_blocked_resource_findings` | grün, siehe unten |
| 6 gleiches Verhalten ohne Rendering | `allow_and_block_with_listed_host_give_the_same_rows_without_rendering` | grün |
| 6 gleiches Verhalten mit Rendering (2 Threads, `rendering.tabs=2`) | `requires_chromium_allow_and_block_with_listed_host_give_the_same_rows_with_rendering` | grün |
| 7 MCP | – | nicht geprüft, siehe unten |

Summe: 8 Tests, 7 grün, 1 rot, 0 übersprungen.

### Zu Prüfpunkt 5
Geprüft wird über die öffentlichen CLI-Exporte: `--export-tabs "JavaScript:Pages With Blocked Resources,Response
Codes:Blocked Resource"` und `--bulk-export "JavaScript:Blocked Resources"`. Die Fixture hat eine Seite nur mit
abgelehnten Ressourcen (`/befunde-privat`) und eine mit einer per robots.txt gesperrten Ressource (`/befunde-robots`) als
Positivkontrolle. Ergebnis: `/befunde-robots` bzw. `/gesperrt/app.js` steht in allen drei Exporten. `/befunde-privat` und
URLs des zweiten Servers stehen in keinem; die Ressourcenliste von `/befunde-privat` führt sie mit „Private target“.

### Zu Prüfpunkt 6: ausgenommene Spalten
Verglichen werden alle Spalten von `q_urls` und `q_links` als sortierte Zeilenmenge, ohne diese:
- `url_id`, `source_url_id`, `target_url_id`: laut `q_columns` „stabil innerhalb der Datei, nicht über Crawls hinweg“;
  verglichen wird stattdessen über die Adressspalten.
- `response_time`: gemessene Laufzeit.
- `crawl_timestamp`: Zeitpunkt des Abrufs.

Alle übrigen Spalten waren gleich, auch `hash`, Größen, Tiefe, Linkzähler und `last_modified`. Die Fixture hat Links, eine
301-Weiterleitung, eine 404-Seite, ein Bild, ein Stylesheet, einen nofollow-Link und einen nur per JavaScript eingefügten
Link (er erscheint nur im Rendering-Lauf, das prüft der Test mit).

## Befunde

1. **`fetch` an eine Loopback-Adresse geht mit `allow` gar nicht vom Browser aus. Mit `block` erscheint er dagegen als
   abgelehnte Ressource.** (rot: `requires_chromium_allow_counterproof_fetch_reaches_the_second_server`)
   - Spec-Stellen: OUT-275, Kriterium „Rendering“ (`fetch`-Aufruf von `http://127.0.0.1:<port2>/`); „Sonst ändert der
     Schutz nichts: … Rendering verhalten sich mit `block` genauso wie ohne“; CRAWL-123 (Renderer nutzt dieselbe
     Zuordnung).
   - Erwartet: Ohne Schutz erreicht der `fetch` der Seite `http://eigen.test:<portA>/ressourcen` den zweiten Server, so wie
     die Skripte und Bilder derselben Seite.
   - Beobachtet: Mit `allow` zählt B 0 Requests für `/ip-fetch.json` und `/name-fetch.json`. Skripte und Bilder (im HTML
     und per JS eingefügt) kommen an. In der Ressourcenliste der Seite fehlen beide `fetch`-URLs ganz. Mit `block`
     stehen sie dort mit „Private target“ (Prüfpunkt 1 grün). Mit gelistetem `fremd.test:<portB>` kommt der `fetch` an
     (Prüfpunkt 3 grün).
   - Aufruf: `openspider --private-targets allow --resolve *.test=127.0.0.1 --set robots.retries=0 --set
     rendering.mode=javascript --set rendering.ajax_timeout_s=1.5 --set threads=1 --crawl
     http://eigen.test:<portA>/ressourcen`. Exit-Code 0, 9 URLs.
   - Folge: Für den `fetch` belegt die Gegenprobe die Nullen aus Prüfpunkt 1 nicht. Rendering mit und ohne Schutz
     verhält sich hier verschieden: Im einen Fall gibt es keine Anfrage, im anderen eine abgelehnte.
   - Ursache unklar. Vermutung, nicht geprüft: die Sperre für Anfragen ins lokale Netz im verwendeten Google Chrome. Sie
     greift nur bei direkter Verbindung, nicht über das Gateway des Schutzes. Ob das Produktverhalten oder eine Eigenheit
     des Browsers ist, muss der Bauer bzw. der Orchestrator klären. Der Test bleibt rot, ich habe ihn nicht angepasst.

Sonst keine Abweichung von der Spec gefunden.

## Nicht geprüft
- **Prüfpunkt 7 (MCP):** Mit den vorhandenen Testhilfen für `openspider mcp` (STDIO) nicht machbar. Ein geschützter
  MCP-Crawl hat keine Positivliste: `OPENSPIDER_ALLOW_PRIVATE_HOSTS` wertet `openspider mcp` nicht aus (Klärung 3). Die
  Startseite selbst läge also auf Loopback und würde abgelehnt (Klärung 2), bevor der Browser etwas rendert. Die
  Testschnittstelle „Loopback gilt als öffentlich“ ist nur aus Rust erreichbar, nicht über das Binary.
- Aus dem Kriterium „Gleiches Verhalten“: Digest-Anmeldung, vertrauenswürdiges Testzertifikat (OUT-270), HSTS, Cookies
  und Sprache. Dafür bräuchte es Anmeldeprofile bzw. eingerichtete Zertifikate über das CLI, ein vertretbarer Aufwand ist
  das nicht. Geprüft ist nur der Rendering-Lauf mit mehr als einem Tab.
- Die Variante des Kriteriums mit „Fixture-Adressen im Test als öffentlich eingestuft“: Die Testschnittstelle ist vom
  Binary aus nicht erreichbar. Verglichen wurde stattdessen `allow` gegen `block` mit gelistetem Hostnamen, wie im
  Auftrag verlangt.
- Fortsetzen, Manifest-Schlüssel, Docker: S1d, nicht Teil von S1c.

## Annahmen
- „Ressourcenliste der Seite“ = die öffentlichen Abfragen `os_store::queries::app_support::selected_links` mit
  `resources = true` und `resource_extras` (Spalte „Blocked By“), wie in UI-036.
- „Befunde zu blockierten Ressourcen“ = Filter „Pages With Blocked Resources“ (TECH-102), Filter „Response Codes ›
  Blocked Resource“ (CRAWL-083) und Export „Blocked Resources“. Gelesen über die CLI-Exporte. Die Dateien werden über
  Namensteile gesucht.
- In beiden Läufen von Prüfpunkt 6 wird dieselbe Positivliste übergeben, sodass sich die Läufe nur im Schalter
  unterscheiden. Ohne `block` bleibt sie nach Klärung 14 wirkungslos.
- Die Kindprozesse laufen ohne geerbte `OPENSPIDER_*`- und Proxy-Variablen, mit eigenem temporären Datenordner.
  `OPENSPIDER_CHROMIUM` würde durchgereicht; auf dem Mini ist die Variable nicht gesetzt, das Produkt fand das
  System-Chrome.

## Hinweis zur Unabhängigkeit
Beim Suchen nach dem Schreibweg der Schalter `rendering.tabs` und `rendering.ajax_timeout_s` hat ein `grep` über
`crates/os-cli/tests/*.rs` versehentlich rund 60 Zeilen aus `crates/os-cli/tests/zielschutz_rendering.rs` des Bauers
angezeigt: Argumentliste und Anfang der Prüfungen. Fixture und Erwartungen dieses Berichts standen zu dem Zeitpunkt schon
fest und kommen aus der Spec. Aus dem gesehenen Text habe ich nichts übernommen, die Datei sonst nicht gelesen. Außerdem
habe ich `git diff --stat` des Bauers gesehen und die öffentliche Abfrage `resource_extras` in
`crates/os-store/src/queries/app_support.rs` gelesen, wie im Auftrag erlaubt.

## Befehle (Mac mini, `$B=/Volumes/osbuild/openspider`, Zielverzeichnis `$B/target-s1c-tests`)
| Schritt | Befehl | Exit |
|---|---|---|
| fmt | `cargo fmt --all --check` | 0 |
| Build | `cargo build -p os-cli --bin openspider` | 0 |
| Clippy, 1. Versuch | `cargo clippy -p os-cli --all-targets -- -D warnings` | 101 (Kompilierfehler im eigenen Test: `column_names()`; behoben) |
| fmt, Clippy, 2. Versuch | wie oben | 0 / 0 |
| Tests, 1. Lauf | `cargo test -p os-cli --test acceptance_s1c_rendering -- --test-threads=1 --nocapture` | 101 (6 grün, 1 rot: Gegenprobe gesamt, nur `fetch` fehlte) |
| Tests, 2. Lauf (Gegenprobe in Skript/Bild und `fetch` getrennt) | wie oben | 101 (7 grün, 1 rot: `…_fetch_…`) |

Am Ende wurde `$B/target-s1c-tests` gelöscht.

## Spec-Unklarheiten
- OUT-275 legt nicht fest, wie sich das Rendering bei einer Anfrage verhalten soll, die der Browser ohne Schutz selbst
  nicht stellt (Befund 1). Offen ist, ob „genauso wie ohne“ dann heißt: keine Zeile in der Ressourcenliste, oder ob eine
  abgelehnte Zeile mit „Private target“ dort stehen darf.
- Für „Befunde zu blockierten Ressourcen“ nennt die Spec nur CRAWL-083 und TECH-102. Ob auch „Internal/External Blocked
  Resource“ unter Response Codes gemeint sind, steht nicht da. Geprüft habe ich nur „Blocked Resource“.
