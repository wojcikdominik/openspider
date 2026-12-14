# F2 – Rendering von Seiten auf privaten Adressen (CRAWL-078, Nachtrag 14.12.2026)

Zweig `fix/rendering-private-adressen` (ab main `309e150b`). Spec: `docs/spec/01-crawl.md` CRAWL-078,
Absatz „Seiten auf privaten Adressen“ und die drei neuen Akzeptanzkriterien; CRAWL-083; OUT-275 Klärung 15.

**Gebauter Umfang: Entscheidung je Seite.** Hat die Engine das Hauptdokument einer Seite von einer
nicht öffentlichen Adresse erhalten, lädt der Browser es selbst (statt die Antwort der Engine über
`Fetch.fulfillRequest` eingespielt zu bekommen). Dann kennt Chromium die Adresse aus seiner eigenen
Verbindung, ordnet die Seite richtig ein und lädt ihre Unterressourcen wie bei jeder anderen Seite.
Alle übrigen Seiten bleiben unverändert (eingespielte Antwort, Abschottung des Browsers bleibt).

## 1. Nachweis des Fehlers vor dem Fix

Probe am echten Browser auf dem Build-Rechner (Google Chrome 159.0.8154.58, das Chrome, das die
Rust-Tests dort über `provision` finden): eigener CDP-Treiber in Node (ohne Abhängigkeit, nur
Build-Rechner-Baum), Fixture-Server mit Request-Log und Kennzeichen `x-probe-engine` für den Abruf der
„Engine“, Seite `http://site.test:P/page.html`, `site.test` und `other.test` per `--host-resolver-rules`
auf 127.0.0.1. Die Seite lädt Stylesheet, drei externe Skripte (gleicher Ursprung, anderer Port,
zweiter Hostname) und ruft per `fetch()` vier Ziele ab (gleicher Ursprung, anderer Port, zweiter
Hostname, 127.0.0.1), dann ein eingefügtes `<img>`.

| Lieferweg Hauptdokument | Ergebnis im DOM | Requests des Browsers am Server | Ereignisse |
|---|---|---|---|
| `Fetch.fulfillRequest` (Stand main) | alle `fetch()` = Fehler, kein Skript gelaufen | **0** (nur der Engine-Abruf) | je Ressource Konsole „… blocked by CORS policy: The request client is not a secure context and the resource is in more-private address space `loopback`“ und `Network.loadingFailed` mit `corsErrorStatus.corsError = InsecureLocalNetwork`; Hauptdokument `responseReceived` ohne `remoteIPAddress` |
| Browser lädt selbst (`Fetch.continueRequest`) | alle `fetch()` = 200, alle drei Skripte gelaufen | 11 (Dokument, CSS, 3 Skripte, 4 fetch, Bild, favicon) | `clientSecurityState.initiatorIPAddressSpace = Loopback`, Antwort mit `remoteIPAddress 127.0.0.1` |

Ergänzend: Seite auf `http://127.0.0.1:P` bzw. `http://localhost:P` (eingespielt) ist ein sicherer
Kontext; gleicher Ursprung geht, jeder andere Loopback-Ursprung scheitert mit „Permission was denied for
this request to access the `loopback` address space“ (`initiatorIPAddressSpace = Unknown`,
`localNetworkAccessRequestPolicy = PermissionBlock`). Deshalb liefen die bisherigen Tests auf
`127.0.0.1` scheinbar: gleicher Ursprung war erlaubt, und Abrufe fremder Ursprünge im Serverlog stammten
von den Ressourcen-Abrufen der Engine.

Ein Unterschied zum Befund vom 14.12.: Bei dieser Chrome-Version erscheint je blockierter Ressource
durchaus ein `Network.loadingFailed` (mit `corsErrorStatus`); die Erfassung blockierter Ressourcen
(CRAWL-083) wertet nur robots/Ausschluss und HTTP-Fehler aus, deshalb tauchten sie dort nicht auf.

Der Fehler ist zusätzlich als Regressionsprobe im Test festgehalten
(`requires_chromium_page_on_loopback_host_loads_its_subresources`, erster Lauf ohne Adresse = alter
Weg: kein Request, keine Skriptwirkung).

## 2. Gewählter Umfang und verworfene Wege

Geprüft am selben Browser (Probe-Läufe `p0` … `p7`, Logs unter `$B/wt/f2-probe/`):

| Weg | Beleg | Bewertung |
|---|---|---|
| **Browser lädt das Hauptdokument einer nicht öffentlichen Seite selbst** (gewählt) | `p2`: alles lädt, Adressraum `Loopback` aus der echten Verbindung | je Seite, ohne Schalter, Chromium entscheidet selbst; Preis: zweiter Abruf des Hauptdokuments (Abschnitt 5) |
| Startschalter `--disable-features=LocalNetworkAccessChecks` | `p3`: alles lädt | gilt für den ganzen Browser; je Seite nur mit zwei Browser-Instanzen. Dann liefen auch öffentliche Dokumente innerhalb einer privaten Seite (iframes, spätere Navigationen, Popups) ohne Prüfung – Verstoß gegen die Sicherheitsanforderung; außerdem bräuchte die Wahl der Instanz die echte Gegenstellenadresse des Engine-Abrufs (siehe unten). Schalternamen wechseln (PNA: `BlockInsecurePrivateNetworkRequests`, `PrivateNetworkAccess…`; LNA ab 138: `LocalNetworkAccessChecks`); ein unbekannter Name wird still ignoriert |
| `Target.createBrowserContext` mit `originsWithUniversalNetworkAccess` (je Kontext = je Seite) | `p4`: wirkungslos, alles blockiert | verworfen |
| `Browser.setPermission` `local-network-access` bzw. `loopback-network`/`local-network` je Kontext | `p5`: „Permission can't be granted in current context.“ (unsicherer Kontext) | verworfen |
| DevTools-Protokoll: Adressraum setzen | `p0`: Protokoll von Chrome 159 kennt `IPAddressSpace`, `LocalNetworkAccessRequestPolicy`, `resourceIPAddressSpace` nur als Meldung, keinen Befehl zum Setzen; `fulfillRequest` hat keinen Adressparameter | nicht möglich |
| Je Crawl (Mindestumfang) | wie Schalter | schwächer als je Seite: öffentliche Seiten eines Crawls mit privater Start-URL verlören die Abschottung; nicht nötig |

Je Seite geht also mit vertretbarem Aufwand; gebaut ist je Seite.

**Welche Adresse entscheidet.** Die Engine (`render_glue::Session::page_address`) ermittelt die Adresse,
unter der sie den Host der Seite erreicht: IP-Literal, sonst die Host-Zuordnung des Crawls (CRAWL-123,
`os_fetch::resolve::HostResolver::lookup_override`), sonst der System-Resolver (erste Adresse, 5 s
Zeitgrenze, je Host einmal pro Crawl). Das ist nicht wörtlich die Gegenstellenadresse des Engine-Abrufs –
die liefert `os-fetch` nicht, und sie nachzurüsten hätte `HttpResponse` an rund 20 Stellen und
`os-fetch/src/client.rs` geändert, das auf `rel/1.1` stark abweicht. Für die Sicherheit ist das ohne
Bedeutung: Die Adresse wählt nur, **wer** das Hauptdokument lädt. Lädt der Browser selbst, ordnet
Chromium die Seite nach seiner eigenen Verbindung ein; eine falsche Antwort (etwa DNS-Rebinding) kann
eine öffentliche Seite höchstens ein zweites Mal laden lassen, nie öffnen. Spec-Abweichung siehe 9.

**Einordnung öffentlich / nicht öffentlich:** `os_render::api::is_non_public_address` (Loopback, private
IPv4-Netze, CGNAT 100.64/10, Link-local IPv4/IPv6, ULA fc00::/7, unspezifiziert, IPv4-gemappte IPv6
nach ihrer IPv4). Eigene kleine Funktion ohne Bezug auf `os_fetch::guard` (gibt es auf `rel/1.1` nicht);
später mit der Adressmenge von OUT-275 zusammenführbar.

## 3. Abschottung öffentlicher Seiten

- Der Code schaltet keine Prüfung des Browsers ab: kein Startschalter, keine Berechtigung, kein
  CDP-Befehl. Einzige Änderung: Für Seiten von nicht öffentlicher Adresse entfällt das Einspielen der
  Engine-Antwort (`RenderOpts::browser_loads_main_document`, `intercept.rs`).
- Öffentliche oder unbekannte Adresse → eingespielte Antwort wie bisher → Chromium sieht `Unknown` und
  blockiert Anfragen in nicht öffentliche Adressräume (Test 2 unten: 0 Requests an das Loopback-Ziel bei
  `None`, `203.0.113.7` und `2001:db8::7`; Gegenprobe mit `127.0.0.1` zeigt, dass dieselbe Seite das Ziel
  sonst erreicht – die Null ist nicht leer).
- Öffentliche Dokumente innerhalb einer privaten Seite (iframe, Navigation, Popup) prüft Chromium nach
  ihrer eigenen Verbindung; sie bleiben abgeschottet.
- Geschützte Browser (`protected_network`, MCP-Gateway, OUT-275 Klärung 15) und Browser mit manuellem
  Proxy spielen immer ein (Unit-Test und Test 3). Grund für den Proxy: Dort kennt Chromium nur die
  Proxy-Adresse; ein Proxy auf Loopback dürfte keine Seite „privat“ machen.
- Testhilfe „gilt als öffentlich“: nur im Testcode. os-render-Tests übergeben eine öffentliche oder keine
  Adresse; der Engine-Test umhüllt den echten Renderer (`EngineDeps::renderer`, bestehende Schnittstelle)
  und meldet Seiten unter `/public/` mit `203.0.113.7`. Kein Schalter, keine Umgebungsvariable, kein
  Konfigurationsschlüssel.

## 4. Chromium-Version und andere Versionen

Belegt mit Google Chrome 159.0.8154.58 (macOS arm64, Build-Rechner). Die Lösung hängt an keinem
Schalternamen und keinem Protokollbefehl außer den seit Langem vorhandenen `Fetch.continueRequest` /
`Fetch.fulfillRequest`. Bei jeder Version gilt: Für öffentliche Seiten ist das Verhalten Byte für Byte
das bisherige (eingespielte Antwort, Version entscheidet wie heute). Für private Seiten wendet die
Version ihre eigene Regel auf eine echte Verbindung an – ältere Versionen ohne PNA/LNA blockierten
ohnehin nichts, künftige strengere Regeln (etwa Berechtigung auch für Loopback→Loopback) würden die
Seite höchstens wieder einschränken, nie eine öffentliche Seite öffnen.

## 5. Was sich für Seiten auf nicht öffentlichen Adressen sonst ändert

| Eigenschaft | Öffentliche Seite | Seite auf nicht öffentlicher Adresse |
|---|---|---|
| Antwort-Wiederverwendung Hauptdokument (CRAWL-078) | unverändert (0 Browser-Abrufe, Tests 2 und 4) | **zweiter Abruf durch den Browser** (genau einer; Tests 1, 4 und `render_chromium.rs`). Grund: Chromium kennt die Adresse nur aus einer eigenen Verbindung. Das gerenderte DOM stammt aus dieser zweiten Antwort; liefert der Server beim zweiten Mal anderes, rendert der Browser das |
| User-Agent, Header, Anmeldung | unverändert | zweiter Abruf läuft durch dieselbe Abfangstelle wie jede Ressource: UA-Override, `RequestIdentity`-Header (konfigurierte Header, Accept-Language, Authorization), 401 über `auth_response` der Engine (Test 1 prüft UA, Header) |
| Cookies | unverändert | Browser-Cookies des Kontexts gehen mit (Test 1); ein `Set-Cookie` der zweiten Antwort landet im Browser und wird wie jedes Browser-Cookie in die Engine zurückgespielt; Cookie-Sperre entfernt beides wie bisher |
| robots.txt (CRAWL-083) | unverändert | Hauptdokument und Ressourcen wie bisher über die Ressourcenrichtlinie |
| Mitschnitt Netzwerk / blockierte Ressourcen | unverändert | Hauptdokument erscheint mit echten Übertragungsdaten; Unterressourcen werden jetzt tatsächlich geladen, ihre HTTP-Fehler erscheinen daher als blockierte Ressourcen (z. B. 404 für `/favicon.ico`, wie bei öffentlichen Seiten) |
| Zahl der Tabs, Screenshot, gerendertes HTML | unverändert | unverändert (Inhalt jetzt mit Unterressourcen) |
| Namensauflösung | – | eine zusätzliche Auflösung je Host und Crawl in der Engine (zwischengespeichert) |

## 6. Kriterium → Test

| Kriterium (CRAWL-078) | Test |
|---|---|
| Seite auf Hostname → Loopback: Skript, Stylesheet, `fetch()` je vom selben Ursprung, anderem Port, zweitem Hostnamen; Browser stellt jede Anfrage, Skript ändert DOM, Ergebnis enthält Änderung | `crates/os-render/tests/render_private_address.rs::requires_chromium_page_on_loopback_host_loads_its_subresources` |
| Seite gilt als öffentlich, Skript spricht Loopback per `fetch()` und eingefügtem `<img>` an: 0 Anfragen, Seite trotzdem gerendert | `…::requires_chromium_public_page_cannot_reach_loopback_through_the_browser` |
| Crawl mit öffentlicher Start-URL und interner Seite auf nicht öffentlicher Adresse und umgekehrt; Test nennt den Umfang | `crates/os-engine/tests/render_private_address.rs::requires_chromium_scope_per_page_in_mixed_crawls` (Umfang: je Seite) |
| Geschützte/Proxy-Wege unverändert | `…::requires_chromium_manual_proxy_keeps_the_replayed_main_document`; Unit `api::document_read_tests::only_unprotected_pages_from_non_public_addresses_are_loaded_by_the_browser`; os-mcp-Tests unverändert |
| Adressmenge | Unit `api::document_read_tests::non_public_addresses_follow_the_addendum_ranges` |

Unterscheidung Browser/Engine: In den os-render-Tests liefert der Test die Engine-Antwort selbst und
setzt das Serverlog danach zurück – jeder Request danach stammt vom Browser. Im Engine-Test sind die
Ziele `fetch()`-Adressen ohne Link, das eingefügte `<img>` wird nach dem Laden wieder entfernt (taucht
im gerenderten DOM nicht als Bildlink auf), und das Ergebnis steht im DOM.

Fixture: `tests/fixtures/render-private-address/`.

## 7. Geändertes bestehendes Testergebnis (Meldung)

`crates/os-engine/tests/render_chromium.rs::headless_engine_reuses_response_and_stores_browser_facts`
erwartete für `/` genau einen Request („main response reused“). Die Fixture liegt auf 127.0.0.1, also
nicht öffentlich; mit dem Fix lädt der Browser das Hauptdokument selbst – der Test wurde rot (2 statt 1).
Angepasst auf **genau 2** (Engine + genau ein Browser-Abruf), mit Kommentar. Die Wiederverwendung für
öffentliche Seiten prüfen jetzt Test 2 (os-render) und der Engine-Test (`/public/start.html` genau 1).
Bitte bei der Abnahme bestätigen oder verwerfen; sonst wurde kein bestehender Test geändert.

## 8. Befehle und Exit-Codes

Build-Rechner (`100.110.232.127`), Worktree `$B/wt/f2`, jeder Schritt einzeln unter `lockf -k $B/heavy.lock`,
`CARGO_TARGET_DIR=$B/target-f2` (danach gelöscht), Logs `$B/wt/f2-gate-*.log`, Stand = Commits unten.

| Befehl | Exit | Ergebnis |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | |
| `cargo test --no-fail-fast -p os-render -- --skip zeitbudget::` | 0 | 70 bestanden, 0 fehlgeschlagen, 1 ignoriert (vorhandener Benchmark `requires_chromium_screenshot_overhead_100_pages`) |
| `cargo test --no-fail-fast -p os-engine -- --skip zeitbudget::` | 0 | 498 / 0 / 4 ignoriert (vorhandene P28-Benchmarks) |
| `cargo build -p os-cli --bin openspider` | 0 | |
| `cargo test --no-fail-fast -p os-mcp -- --skip zeitbudget::` | 0 | 267 / 0 / 0 |
| `cargo test --no-fail-fast -p os-cli -- --skip zeitbudget::` | 0 | 370 / 0 / 0 |

Chromium-Tests liefen echt (Chrome 159.0.8154.58), keiner übersprungen: os-render
`render_private_address` (3), `render_chromium` (16, plus 1 ignorierter Benchmark), `login_capture`,
`render_proxy`, die `requires_chromium_*`-Unit-Tests in `browser.rs`, `snippets`, `axe`; os-engine
`render_private_address` (1), `render_chromium` (9). Fehlendes Chromium ist in diesen Tests ein Fehler,
kein Überspringen.

Zwischenläufe: vor der Anpassung von Abschnitt 7 war `render_chromium::headless_engine_reuses_response_and_stores_browser_facts`
rot (2 statt 1); zwei eigene Tests wurden während der Entwicklung korrigiert (CORS-Vorabanfrage durch
`RenderOpts::headers` statt der Engine-`RequestIdentity`; 404 für `/favicon.ico` als blockierte Ressource –
jetzt `data:`-Icon in der Fixture).

## 8a. Cherry-Pick-Probe auf `rel/1.1`

`git worktree add --detach …/f2-backport-probe rel/1.1` (8fa23db8), `git cherry-pick -n 9b67d06d c8859dff d7bc6641`:
**ohne Konflikt** (Exit 0; `worker.rs` automatisch zusammengeführt). Auf `rel/1.1` vorhanden:
`os_fetch::resolve::HostResolver::lookup_override`, `os_engine::testing::{site_fetcher, test_deps}`,
`EngineDeps::renderer`, `TestSite::reset_request_log`, `RequestRecord::header`; `crates/os-render` ist auf
beiden Linien gleich. Danach `git reset --hard` im Probe-Worktree und `git worktree remove`; `rel/1.1`
unverändert, nichts gepusht. Nicht gebaut auf `rel/1.1` (nicht beauftragt) – das übernimmt die CI beim
Rückportieren. Der Bericht (Commit 4) ist für die Rückportierung nicht nötig.

## 8b. Geänderte Dateien

- `crates/os-render/src/api.rs` – `RenderOpts::main_response_address`, `is_non_public_address`,
  `RenderOpts::browser_loads_main_document`, zwei Unit-Tests
- `crates/os-render/src/intercept.rs` – Einspielen nur noch ohne nicht öffentliche Adresse
- `crates/os-engine/src/render_glue.rs` – `Session::page_address` (mit Zwischenspeicher)
- `crates/os-engine/src/worker.rs` – Adresse an beiden Render-Aufrufen setzen
- `crates/os-engine/tests/render_chromium.rs` – erwartete Abrufzahl `/` (Abschnitt 7)
- neu: `crates/os-render/tests/render_private_address.rs`, `crates/os-engine/tests/render_private_address.rs`,
  `tests/fixtures/render-private-address/` (`page.html`, `public.html`, `public/start.html`, `intra.html`,
  `scenario.toml`)
- neu: dieser Bericht

Keine neue Abhängigkeit; `Cargo.toml`, `Cargo.lock`, `package.json`, Spec, `CHANGELOG.md`, `docs/release/`
und CI unverändert. `os_fetch::guard` wird nicht benutzt.

## 9. Spec-Unklarheiten / offene Punkte

1. „Maßgeblich ist die Adresse, von der die Engine das Hauptdokument erhalten hat“: gebaut ist die
   Adresse aus der Auflösung der Engine (Abschnitt 2), nicht die Gegenstellenadresse des Abrufs. Für die
   Sicherheit ohne Bedeutung, weil Chromium nach eigener Verbindung entscheidet.
2. Das Kriterium „lädt keine URL zweimal“ gilt für Seiten auf nicht öffentlichen Adressen nicht mehr
   (Abschnitt 5). Vorschlag für die Spec: im Nachtrag ausdrücklich als Folge nennen.
3. Mit manuellem Proxy bleibt eine private Seite wie bisher eingeschränkt (Chromium kennt dort nur die
   Proxy-Adresse). Nicht Teil des Nachtrags; ggf. eigene Klärung.
4. Zusammenführung von `is_non_public_address` mit der Adressmenge von OUT-275 (`os_fetch::guard`).
