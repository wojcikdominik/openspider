# S1e – unabhängige Abnahmetests: App führt geschützte Crawls geschützt weiter (OUT-275, Klärung 7)

Zweig `paket/s1e-app-geschuetzt-tests`, Testagent (Opus 5.5), nur aus `docs/spec/06-output-ops.md` OUT-275 (Abschnitt
„Fortsetzen“, Akzeptanzkriterium „Fortsetzen“, Klärungen 3, 5, 7, 8, 14, 17, 18). Bericht und Tests des Bauers nicht
gelesen.

## Ergebnis

`crates/os-app/tests/acceptance_s1e_app.rs`: 14 Tests, alle grün. `crates/os-app/tests/acceptance_s1d_app.rs`: 4 Tests,
alle grün (angepasst, siehe unten). Kein roter Test.

## Spec-Aussage → Test → Ergebnis

| Spec-Aussage | Test (`acceptance_s1e_app.rs`) | Ergebnis |
|---|---|---|
| Kl. 7: `block` ohne Positivliste, „Fortsetzen“ läuft geschützt; privates Ziel 0 Verbindungen und „Blocked (private target)“; erreichbares Ziel abgerufen; Manifest bleibt `block`/`0` | `resume_of_a_block_crawl_runs_protected_and_stays_block` | grün |
| dasselbe für „URLs hinzufügen“ | `add_urls_on_a_block_crawl_runs_protected_and_stays_block` | grün |
| dasselbe für „Neu crawlen“ | `recrawl_on_a_block_crawl_runs_protected_and_stays_block` | grün |
| Abschnitt „Fortsetzen“ („in jeder Oberfläche“) + Kl. 7: auch ein mit `--private-targets block` begonnener CLI-Crawl wird in der App geschützt neu gecrawlt und erweitert, bleibt `block` | `a_cli_block_crawl_is_continued_protected_in_the_app` | grün |
| Kl. 5 + Kl. 7 („derselbe Schutz wie ein Crawl ihres MCP-Servers“): mit manuellem Proxy keine Ablehnung, 0 Verbindungen zum Proxy, direkt verbunden | `protected_continuation_connects_directly_despite_a_manual_proxy` | grün |
| Kl. 7: `block` mit Positivliste (`private_targets_exceptions = 1`), „Fortsetzen“ abgelehnt mit Hinweis, 0 Requests, Datei und Manifest unverändert; Schlüssel in `de.ftl` und `en.ftl`, Text nennt die Liste erlaubter Hosts | `resume_of_a_block_crawl_with_allow_list_is_refused` | grün |
| dasselbe für „URLs hinzufügen“ | `add_urls_on_a_block_crawl_with_allow_list_is_refused` | grün |
| dasselbe für „Neu crawlen“ | `recrawl_on_a_block_crawl_with_allow_list_is_refused` | grün |
| „Ohne Schalter ändert sich nichts“: Crawl ohne Schutz, „Fortsetzen“ ruft privates Ziel (Loopback) ab, Manifest `allow` | `resume_of_an_unprotected_crawl_fetches_private_targets_as_before` | grün |
| dasselbe für „URLs hinzufügen“ | `add_urls_on_an_unprotected_crawl_fetches_private_targets_as_before` | grün |
| dasselbe für „Neu crawlen“ | `recrawl_on_an_unprotected_crawl_fetches_private_targets_as_before` | grün |
| Kl. 3: `OPENSPIDER_PRIVATE_TARGETS=block` in der Prozessumgebung bindet die App nicht | `the_environment_variable_does_not_bind_the_app_continuation` | grün |
| Kl. 17 (mit 14): Positivliste ohne `block` zählt nicht (`allow`/`0`), App führt wie ohne Schutz weiter | `an_allow_list_without_block_does_not_count_and_the_app_continues_as_before` | grün |
| Kl. 7: „Entfernen“ für jeden Crawl erlaubt, ruft nichts ab (block ohne Liste, block mit Liste, ohne Schutz) | `remove_is_allowed_for_every_crawl_and_fetches_nothing` | grün |

Fehlerschlüssel der Ablehnung: `err-crawl-private-targets` (Code `Permission`). Die Prüfung legt keinen Wortlaut fest:
Sie verlangt nur, dass der Text in beiden Katalogen `apps/desktop/src/i18n/errors/i18n/{de,en}.ftl` steht und „Host“ sowie
„Liste“ bzw. „host“ sowie „list“ enthält.

## Ausgangslagen und warum

- **`block` ohne Positivliste: MCP-Dienst der App.** `os_app::mcp::session::Access(app.downgrade())` mit
  `SessionAccess::start_configured(…, DomainPolicy::new(&[], false))`. Das ist die Sitzungsschnittstelle, die der
  MCP-Server der App für `start_crawl` aufruft, mit der Regel einer MCP-Konfiguration ohne `allow_private_targets`. So
  entsteht genau der Fall, den Klärung 7 nennt: Ein Agent hat den Crawl über den MCP-Server der App gestartet. Das
  Manifest ist danach `block`/`0` und wird als Voraussetzung geprüft. Den HTTP-Weg mit Token habe ich nicht genommen, weil
  er für die Frage nichts beiträgt.
- **Zusätzlich `block` aus dem CLI:** `os_cli::main_entry` im Prozess, mit `--private-targets block` und eigener
  Host-Auflösung `www.site.test=127.0.0.1` in der `.osconfig`. Die CLI blockiert das Ziel (0 Verbindungen, Kl. 6).
- **`block` mit Positivliste:** Den Fall kann nur das CLI erzeugen (App und MCP haben keine Liste). Aufruf:
  `--private-targets block --allow-private-host eigen.test:<port>`, Host-Auflösung `eigen.test=127.0.0.1`. Manifest
  `block`/`1` wird als Voraussetzung geprüft. Für „Fortsetzen“ setzt der Test den Zustand per `set_meta("state", "Paused")`
  auf „Pausiert“, wie in S1d.
- **Ohne Schutz:** `crawl.start` der App (Spider, Subdomains), Namen über die Host-Auflösung der Konfiguration.
- **Pausieren für „Fortsetzen“:** Der Fixture-Server hält `/hold` fest, bis der Test ihn freigibt. Während `/hold`
  läuft, pausiert der Test mit `crawl.pause` und gibt danach frei. Als Voraussetzung wird geprüft, dass `/p2` und das
  private Ziel noch offen sind.
- **Netz:** Es gibt zwei eigene Fixture-Server mit Zählern für Verbindungen und Request-Pfade. Unter Schutz liegt der
  erreichbare Server auf `127.0.0.1`, der private auf `[::1]`. Die Testschnittstelle aus OUT-275 „Testfixture“
  (`os_app::session::protection::attach_test_network`, `os_fetch::guard::TestNetwork`) wird am `App`-Objekt angehängt:
  Sie löst `www.site.test` → `127.0.0.1` auf (per `treat_as_public` als öffentlich eingestuft) und
  `intern.site.test` → `::1` (bleibt privat). Ohne Schutz liegen beide Server auf `127.0.0.1`, das ist Loopback und
  damit ein privates Ziel. Es gibt keine Verbindung nach außen; Hostnamen liegen unter `.test`. Die Tests laufen seriell,
  weil das CLI im Prozess die Prozessumgebung liest.

## Befund zu `acceptance_s1d_app.rs`

**Warum die Datei grün ist:** Ihre Fixture `cli_crawl(…, block = true)` erzeugt einen `block`-Crawl **mit Positivliste**
(`--allow-private-host eigen.test:<port>`), also `private_targets_exceptions = 1`. Nach heutiger Klärung 7 lehnt die App
genau diesen Fall weiter ab. Die drei Ablehnungstests prüfen also nach wie vor Richtiges: Ablehnung, 0 Requests, Datei
unverändert, Hinweis in beiden Sprachen. Der Gegentest ohne Schutz gilt unverändert („Ohne Schalter ändert sich
nichts“). Ihre Kommentare zitierten aber die frühere Fassung („lehnt … für einen mit block begonnenen Crawl ab“). Den
Fall, den die Spec-Änderung betrifft (`block` ohne Positivliste), hat die Datei nie hergestellt. Deshalb ist die
Änderung dort unbemerkt geblieben.

**Änderungen (keine Lockerung):**

| Stelle | Änderung | Begründung |
|---|---|---|
| Modulkommentar | beschreibt jetzt „`block` und Positivliste“ und verweist für `block` ohne Liste auf `acceptance_s1e_app.rs` | Kl. 7 heutige Fassung: Ablehnung nur bei `private_targets_exceptions = 1` |
| `cli_crawl` | neue Voraussetzung: `private_targets_exceptions` ist `1` (mit `block`) bzw. `0` (ohne) | macht die Ausgangslage ausdrücklich, auf der die Ablehnung nach Kl. 7 beruht; `0` ohne `block` nach Kl. 17 |
| `assert_refused` | nur der Meldungstext: „block-Crawl mit Positivliste“ | Anpassung an Kl. 7 |
| Kommentare der drei Ablehnungstests | zitieren die heutige Kl. 7 und verweisen auf die neuen Tests für `block` ohne Liste | Kl. 7 heutige Fassung |

Keine Erwartung wurde entfernt oder umgekehrt. Testnamen und Assertions bleiben gleich.

## Rote Tests

Keine. Hinweis zum Verlauf: In der ersten Fassung startete `a_cli_block_crawl_is_continued_protected_in_the_app` die CLI
mit der wörtlichen Start-URL `http://127.0.0.1:<port>/`. In der App wurde sie danach nicht abgerufen (Zeitüberschreitung
nach 60 s). Die Ursache liegt im Testaufbau, nicht im Produkt: Die Einstufung „gilt als öffentlich“ der Testschnittstelle
wirkt auf Adressen, die der Schutz nach der Namensauflösung prüft. Eine wörtliche private Adresse in der URL weist schon
die Vorprüfung der MCP-Regel ab (AGENT-020, Kl. 2: „Steht die Adresse wörtlich in der URL …“). Das passt zu „derselbe
Schutz wie ein Crawl ihres MCP-Servers“. Der Test nutzt jetzt einen Hostnamen mit eigener Host-Auflösung.

## Nicht prüfbare Fälle

- **Rückfall der Engine** (Kl. 7: „Die Engine weist jeden dieser Wege ab, wenn der Abruf keinen Schutz meldet“): Über
  die Kommandos der App gibt es keinen Weg, der ungeschützt bis zur Engine kommt. Prüfen ließe sich das nur unterhalb
  der App-Kommandos; das ist nicht Teil dieser Abnahme.
- **Übernehmen eines verwaisten CLI-Crawls (OUT-286):** Nicht eigens hergestellt. Abgedeckt ist nur ein abgeschlossener
  CLI-`block`-Crawl, den die App öffnet, neu crawlt und erweitert.
- **Kl. 18 (migrierte ältere Datei, beide Schlüssel `NULL`):** Ohne eigene Fixture nicht geprüft. Die Dateien
  `schema-v5/v6-html.ospider` zeigen auf fremde Fixture-Hosts. Ein Test hätte nur „Entfernen“ prüfen können.
- **JavaScript-Rendering beim Weiterführen:** Nicht geprüft. Das bräuchte Chromium; Kl. 15 betrifft vor allem S1c.

## Spec-Unklarheiten

1. **Testschnittstelle und wörtliche Adressen:** Die Testfixture von OUT-275 sagt nicht, ob „Loopback gilt als öffentlich“
   auch für eine wörtlich in der URL stehende Adresse gilt. Für MCP und App weist die Vorprüfung nach AGENT-020 sie
   vorher ab. Ein Satz in der Testfixture würde spätere Testautoren vor derselben Falle bewahren.
2. **Kl. 5 für die Oberfläche:** Kl. 5 nennt nur Crawls, „die über MCP gestartet oder fortgesetzt werden“. Dass auch die
   Oberfläche beim geschützten Weiterführen den Proxy nicht benutzt und nicht ablehnt, folgt erst aus Kl. 7 („mit
   demselben Schutz wie ein Crawl ihres MCP-Servers“). Der Test geht davon aus. Ein ausdrücklicher Satz wäre klarer.
3. **Kl. 3 für die Oberfläche:** Kl. 3 schließt nur den MCP-Server der App ausdrücklich aus. Dass die Variable auch die
   Oberfläche nicht bindet, folgt aus „bindet das CLI und `openspider mcp`“ sowie „Ohne Schalter … App … wie bisher“. Der
   Test geht davon aus.
4. **„URLs hinzufügen“ in Listen-Crawls:** CRAWL-131 nennt das Hinzufügen nur für Spider-Crawls. Alle Tests nutzen deshalb
   Spider-Crawls mit `all_subdomains`, damit `intern.site.test` zum Crawl gehört.

## Befehle und Exit-Codes (Build-Rechner, Zielverzeichnis `$B/target-s1e-tests`)

| Schritt | Exit |
|---|---|
| `rustfmt --edition 2021` auf die zwei Testdateien | 0 |
| `cargo test -p os-app --test acceptance_s1e_app --test acceptance_s1d_app --no-run` | 0 |
| `cargo test -p os-app --test acceptance_s1e_app --test acceptance_s1d_app` (1. Lauf) | 101 (1 rot, Testaufbau, s. o.) |
| `cargo test -p os-app --test acceptance_s1e_app -- a_cli_block` (nach Umbau) | 0 |
| `cargo fmt --all --check` | 0 |
| `cargo clippy -p os-app --all-targets -- -D warnings` | 0 |
| `cargo test -p os-app --test acceptance_s1e_app --test acceptance_s1d_app` (Endstand) | 0 (s1e 14/14, s1d 4/4) |
| `rm -rf $B/target-s1e-tests` | gelöscht |

## Was ich vom Bauer gesehen habe

Den Bauerbericht `docs/plan/M4-reports/s1e-app-geschuetzt.md` und seine Tests (`zielschutz_app.rs`,
`zielschutz_fortsetzen.rs`) habe ich nicht geöffnet. Gesehen habe ich:

- die Commit-Titel in `git log --oneline` (z. B. „app: geschützte Crawls geschützt weiterführen (OUT-275, Klärung 7)“);
- Produktivcode, um die Schnittstellen zu finden: `os-app/src/session/protection.rs` (mit Modulkommentar, der die
  Regel von Kl. 7 wiedergibt), `session/control.rs` (Fehlerschlüssel), `commands/crawl.rs` und `crawl_add.rs`,
  `mcp/session.rs`, `os-fetch/src/guard/testing.rs`, einen Ausschnitt von `guard.rs`, `os-mcp/src/permissions.rs`
  (`check_url`) und `target.rs` (Vorprüfung), `os-engine/src/lifecycle.rs` (Bereichsprüfung bei „URLs hinzufügen“);
- die Einträge `err-crawl-private-targets` in beiden Sprachkatalogen, wie im Auftrag vorgesehen.

Die Erwartungen der Tests stammen aus der Spec. Den Code habe ich nur für Aufrufwege und den Aufbau der Fixtures
gelesen: Spider statt Liste, Hostname statt wörtlicher Adresse.
