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

## 10. Nacharbeit: kein Fall schlechter als vor F2

Anlass: Integrationsprobe mit S1c. Eine HTTPS-Seite auf einem Hostnamen, der auf Loopback zeigt, wird
mit JavaScript gerendert. Ihrem Zertifikat vertraut nur der Abruf der Engine, nicht der Browser. Vor F2
wurde sie gerendert (eingespielte Antwort). Mit F2 scheiterte jedes Rendering mit
`net::ERR_CERT_AUTHORITY_INVALID`.

### 10.1 Befund am echten Browser

Die Probe lief auf dem Build-Rechner mit Google Chrome 159.0.8154.58; die Probe 10.3 lief mit
159.0.8154.59, das Chrome hat sich zwischendurch selbst aktualisiert. Skripte und Logs liegen unter
`$B/wt/f2-probe/probe2.mjs`, `probe3.mjs` und `q-*.log`, `r-*.log`.

In der Probe lädt der Browser das Hauptdokument selbst. Zusätzlich hält ein Fetch-Muster das
Hauptdokument im Antwortstadium an (`requestStage: Response`, `resourceType: Document`). Zwei Wege wurden
verglichen: die Antwort weitergeben (`continueResponse`) oder die Engine-Antwort einsetzen
(`fulfillRequest` im Antwortstadium).

| Fall | Anhalten im Antwortstadium | weitergegeben | Engine-Antwort eingesetzt |
|---|---|---|---|
| alles gleich (200) | Status 200 | Browser-Dokument, Unterressourcen laden (Loopback) | Engine-Dokument, Unterressourcen blockiert (`InsecureLocalNetwork`) wie vor F2 |
| Zertifikat nur für Engine gültig (HTTPS) | `responseErrorReason: Failed` | Fehlerseite, Navigation `net::ERR_CERT_AUTHORITY_INVALID` | Engine-Dokument gerendert wie vor F2 |
| Verbindung abgelehnt | `ConnectionRefused` | Fehlerseite `ERR_CONNECTION_REFUSED` | Engine-Dokument wie vor F2 |
| Weiterleitung nur für den Browser (302) | Status 302 | Browser folgt nach `/elsewhere.html` | Engine-Dokument, keine Weiterleitung |
| Digest-Anmeldung, die nur der Abruf beherrscht | erst `Fetch.authRequired` (Digest), nach `CancelAuth` Status 401 | 401-Seite | Engine-Dokument |
| Serverfehler (503) | Status 503 | 503-Seite | Engine-Dokument |
| Server antwortet nicht | kein Anhalten | Navigation hängt | – (siehe 10.3) |

Das Einsetzen der Engine-Antwort im Antwortstadium verhält sich also genau wie das Einspielen vor F2:
keine Gegenstellenadresse, Unterressourcen wie vorher blockiert. Die Fehlerfälle werden damit nicht
schlechter als vorher, sie bleiben aber auch nicht besser.

### 10.2 Weitere Fälle (aus dem Code belegt)

- **Zertifikate:**
  - `http.ignore_certificate_errors` ist eine Produkteinstellung. Der Abruf wertet sie aus
    (`os-fetch/src/client.rs`, `tls_danger_accept_invalid_certs`), der Browser kennt sie nicht. Sie fällt
    unter den Fall aus 10.1 und ist im Engine-Test geprüft (10.4).
  - Für zusätzliche vertrauenswürdige Zertifikate (`network.trusted_certificates`) lehnt
    `os-render/src/trust.rs` das Rendering vor und nach F2 ab. Das ändert sich nicht.
  - `extra_root_certs` setzen nur Tests und der MCP-Zielschutz (`os-mcp/src/target.rs`). Der MCP-Weg
    ist geschützt und spielt die Antwort weiter ein.
- **Anmeldung:** Digest und NTLM beherrscht nur der Abruf (`os-fetch/src/client.rs`,
  `challenge_digest`, `challenge_ntlm`). Der Browser bekommt dann 401 statt des Status der Engine, und die
  Engine-Antwort wird eingesetzt (Probe und Test). NTLM wurde nicht eigens geprobt; es landet auf
  demselben 401-Weg.
- **Weiterleitungen, Ratenbegrenzung, wechselnde Antworten:**
  - Ein anderer Status als bei der Engine (3xx, 401, 429, 503) führt zum Rückfall.
  - Ein anderer Inhalt mit gleichem Status und gleichem Medientyp bleibt beim Browser. Das ist der
    Normalfall dynamischer Seiten.
  - Ein anderer Medientyp (Inhaltsaushandlung über `Accept`) führt zum Rückfall (Unit-Test).
- **Client-Einstellungen:**
  - Host-Zuordnungen erhält auch der Browser (`render_glue.rs`, `host_resolver_rules`).
  - Die HTTP-Version handelt der Browser selbst aus.
  - Client-Zertifikate kennt `os-fetch` nicht.
  - Ein manueller Proxy behält die eingespielte Antwort (bereits in F2).
  - Bei einem Systemproxy entscheidet der Browser nach den Systemeinstellungen. Scheitert er, greift der
    Rückfall. Das ist nicht eigens geprobt.
- **Hängende Antwort:** siehe 10.3.

### 10.3 Lösung und Grenze

**Grenze:** Das Dokument des Browsers bleibt nur stehen, wenn es denselben Status und denselben Medientyp
hat wie das der Engine. Diese beiden Werte bestimmen das Crawl-Ergebnis. Ein Inhaltsvergleich würde jede
dynamische Seite zurückwerfen.

**Rückfall in derselben Anfrage** (`crates/os-render/src/intercept.rs`, `MainDocument`):
- Nur bei Seiten, die der Browser selbst lädt, wird ein zusätzliches Fetch-Muster gesetzt: genau die
  Haupt-URL, `Document`, Antwortstadium. Öffentliche Seiten sind davon nicht betroffen.
- Die erste Antwort im Antwortstadium wird geprüft: Fehler, anderer Status oder anderer Medientyp führen
  zu `fulfillRequest` mit der Engine-Antwort. Sonst geht die Antwort den bisherigen Weg.
- Der Rückfall kostet keine Zusatzzeit und keinen weiteren Abruf.

**Ausbleibende Antwort** (`crates/os-render/src/page.rs`):
- Der Browser hat die erste Hälfte des Antwort-Timeouts, um sein Hauptdokument zu bekommen.
- Kommt bis dahin nichts, wird die Navigation gestoppt (`Page.stopLoading`). Der Mitschnitt der
  abgebrochenen Navigation wird verworfen (`Capture::restart_navigation`). Dann wird die Seite noch einmal
  aufgerufen, und an der Anfragestufe wird die Engine-Antwort eingespielt.
- Beide Versuche teilen sich das eine Antwort-Timeout. Es kommt kein zweites volles Timeout dazu, und das
  Seitenbudget bleibt unverändert.
- Belegt mit `probe3.mjs`: Eine zweite Navigation zur selben URL bricht Chromium bei laufender erster
  Navigation mit `net::ERR_ABORTED` ab, auch über eine andere CDP-Sitzung. Mit `Page.stopLoading` davor
  rendert sie.
- Die zweite Navigation läuft über eine eigene CDP-Sitzung (`intercept::navigate`). Über chromiumoxide
  lief sie im Test in den Timeout, weil chromiumoxide die erste Navigation noch verfolgt.
- Folge: Eine Seite, deren Server dem Browser langsamer als in der halben Antwortzeit antwortet, wird aus
  der Engine-Antwort gerendert. Das ist genau das Verhalten vor F2.

**Abschottung:** Der Rückfall führt nur auf den alten, eingespielten Weg zurück. Er schaltet keine Prüfung
ab und lässt öffentliche Seiten unberührt. Den Browser Zertifikatsfehler ignorieren zu lassen, ist eine
eigene Funktion und gehört nicht zu diesem Fix.

### 10.4 Tests (`// spec: CRAWL-078`)

| Fall | Test |
|---|---|
| HTTPS, Zertifikat nur für den Abruf gültig; Vergleichslauf auf dem Weg vor F2 (ohne Adresse) liefert dasselbe DOM, der Browser erreicht den Server nicht | `crates/os-render/tests/render_private_address.rs::requires_chromium_https_page_with_certificate_only_the_engine_trusts_is_rendered` |
| Fall der Integrationsprobe als Crawl: HTTPS-Intranetseite, Abruf über Test-CA (`extra_root_certs`) und über `http.ignore_certificate_errors`; gerendertes DOM gleich dem Weg vor F2 | `crates/os-engine/tests/render_private_address.rs::requires_chromium_https_intranet_page_renders_as_before_the_addendum` |
| Browser bekommt 503, 302 oder 401 (Digest), die Engine 200: Engine-Dokument, keine Weiterleitung, genau ein Browser-Abruf | `…::requires_chromium_other_status_for_the_browser_renders_the_engine_response` |
| Server antwortet dem Browser nicht: Rückfall innerhalb des einen Antwort-Timeouts, Laden abgeschlossen, im Mitschnitt nur das gerenderte Hauptdokument | `…::requires_chromium_main_document_without_answer_falls_back_within_the_response_timeout` |
| Grenze Status und Medientyp; URL-Muster | Unit `intercept::tests::browser_document_must_match_the_engine_status_and_media_type`, `…::exact_url_pattern_escapes_fetch_wildcards` |

Fixture: `tests/fixtures/render-private-address/tls.html`. Neue Routen in `scenario.toml`:
`/status-503.html`, `/status-302.html` und `/status-401.html` (über `sequence`: der erste Abruf, also die
Engine, bekommt 200, der zweite, also der Browser, den anderen Status), außerdem `/elsewhere.html` und
`/hang.html`.

**Vorher/nachher:** Die neuen Tests liefen gegen den Stand vor der Nacharbeit, also `be1646a4` mit den
neuen Tests und Fixtures in `$B/wt/f2-red`. Ergebnis: Exit 101, die drei neuen os-render-Tests waren rot,
die drei bisherigen grün. Die Fehler:
- `Renderfehler: net::ERR_CERT_AUTHORITY_INVALID`, derselbe Fehler wie in der Integrationsprobe;
- `Timeout("http://site.test:…/hang.html")`;
- Status 503 statt 200 beim Hauptdokument.

Im Engine-Test (Exit 101) scheiterte der Lauf `ignore_certificate_errors=false` mit
`net::ERR_CERT_AUTHORITY_INVALID`. Der Vergleichslauf auf dem Weg vor F2 renderte in beiden Tests. Mit der
Nacharbeit sind alle grün (10.5).

Ein Hinweis zur Durchführung: Der erste Rot-Lauf war grün und damit ungültig. `git archive` setzt die
Änderungszeiten auf die Commit-Zeit, deshalb hielt cargo die alten Artefakte für aktuell. Nach `touch`
wurde neu übersetzt. Vor dem Abschlusslauf wurde `$B/target-f2` gelöscht und neu aufgebaut.

### 10.5 Abschlussläufe Nacharbeit

Stand: Commits `26b1d1ce` und `1c38bf79` auf dem Build-Rechner. `$B/target-f2` war vorher gelöscht und wurde neu angelegt. Jeder Schritt lief unter `lockf -k $B/heavy.lock`; die Logs liegen in `$B/wt/f2-ngate-*.log`.

| Befehl | Exit | Ergebnis |
|---|---|---|
| `cargo fmt --all --check` | 0 | |
| `cargo clippy --workspace --all-targets -- -D warnings` | 0 | |
| `cargo test --no-fail-fast -p os-render -- --skip zeitbudget::` | 0 | 75 bestanden, 0 fehlgeschlagen, 1 ignoriert (vorhandener Benchmark); vorher 70, dazu 3 neue Chromium-Tests und 2 Unit-Tests |
| `cargo test --no-fail-fast -p os-engine -- --skip zeitbudget::` | 0 | 499 / 0 / 4 ignoriert (vorhandene P28-Benchmarks); vorher 498, dazu 1 neuer Test |
| `cargo build -p os-cli --bin openspider` | 0 | |
| `cargo test --no-fail-fast -p os-mcp -- --skip zeitbudget::` | 0 | 267 / 0 / 0 |
| `cargo test --no-fail-fast -p os-cli -- --skip zeitbudget::` | 0 | 370 / 0 / 0 |

Die Chromium-Tests liefen mit dem echten Browser; keiner wurde übersprungen. Die bisherigen Tests sind unverändert grün, auch `render_chromium.rs` mit der Erwartung aus Abschnitt 7. `$B/target-f2` wurde danach gelöscht.

### 10.6 Cherry-Pick-Probe auf `rel/1.1` (wiederholt)

Ablauf: `git worktree add --detach …/f2-backport-probe2 rel/1.1` (8fa23db8), dann
`git cherry-pick -n 9b67d06d c8859dff d7bc6641 26b1d1ce 1c38bf79`.

- Ergebnis: Exit 0, ohne Konflikt; `worker.rs` wurde automatisch zusammengeführt.
- `crates/os-render` und `crates/os-testsite` sind auf `rel/1.1` und auf der Basis `309e150b` gleich.
- Alles, was die neuen Tests brauchen, ist auf `rel/1.1` vorhanden: `FetchConfig::from_crawl_config`,
  `http.ignore_certificate_errors`, die Testsite-Routen `sequence` und `hang`, TLS mit SNI-Zertifikaten.
- Danach `git reset --hard` und `git worktree remove`. `rel/1.1` ist unverändert, nichts wurde gepusht.
  Auf `rel/1.1` gebaut wurde nicht.

### 10.7 Geänderte Dateien (Nacharbeit)

- `crates/os-render/src/intercept.rs`: `MainDocument`, `browser_document_differs`, `exact_url_pattern`,
  das Fetch-Muster im Antwortstadium, `navigate`, zwei Unit-Tests
- `crates/os-render/src/page.rs`: Zeitaufteilung und zweite Navigation
- `crates/os-render/src/capture.rs`: `restart_navigation`
- Tests: `crates/os-render/tests/render_private_address.rs` (drei Tests),
  `crates/os-engine/tests/render_private_address.rs` (ein Test)
- Fixtures: `scenario.toml`, `tls.html`

Unverändert geblieben:
- die Erwartung in `render_chromium.rs` (Abschnitt 7, Entscheidung beim Nutzer);
- keine Datei `acceptance_*`;
- keine neue Abhängigkeit;
- Spec und CI.

### 10.8 Offene Punkte (Nacharbeit)

1. Im Rückfall ist die Seite nicht besser dran als vor F2: Unterressourcen auf nicht öffentlichen
   Adressen bleiben blockiert, etwa bei der HTTPS-Intranetseite mit selbst signiertem Zertifikat. Das
   behebt nur eine eigene Funktion, bei der der Browser Zertifikatsfehler ignoriert.
2. Bei einer Seite, die dem Browser langsamer als in der halben Antwortzeit antwortet, entfällt der
   Nutzen von F2. Sie wird wie vor F2 gerendert.
3. Die Grenze „gleicher Status und Medientyp“ lässt einen anderen Inhalt mit gleichem Status zu, etwa
   eine Anmeldeseite mit 200 statt des Inhalts. Die Engine hat in so einem Fall andere Daten als das
   gerenderte DOM. Das galt schon für F2 ohne Nacharbeit. Eine strengere Grenze, etwa über den Inhalt,
   würde dynamische Seiten zurückwerfen.
4. NTLM und der Systemproxy wurden nicht eigens geprobt (siehe 10.2).
