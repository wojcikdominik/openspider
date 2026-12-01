# Bericht mcp/plugin-annotations – Plugin einreichungsfertig fürs Anthropic-Verzeichnis (AGENT-042)

Zweig `mcp/plugin-annotations`, Basis `origin/main` 9d006193, Stand 01.12.2026. Nicht gepusht.

## Wichtigster Befund vorab

Das im Auftrag als „noch nicht gebaut" beschriebene Fix-Paket am Server ist **seit dem 24.11.2026 auf
`main`** (317e5fd7 Annotationen und englische Server-Hinweise, 289f26c9 englische Beschreibungen,
5e37be0f unabhängige Abnahmetests) und wurde **mit 1.0.3 (25.11.) und 1.0.4 (28.11.) ausgeliefert**
(geprüft über `git show v1.0.3:` bzw. `v1.0.4:crates/os-mcp/src/server.rs` und `tools/mod.rs`:
`ToolAnnotations`, englische `SERVER_INSTRUCTIONS`, `HINTS`-Tabelle). 1.0.0 und 1.0.1 haben deutsche
Server-Hinweise und keine Annotationen. Der Vermerk „(Fix-Paket am Server, noch nicht gebaut.)" im
Nachtrag von `docs/spec/10-agent-interface.md` ist damit veraltet; die Spec habe ich nicht geändert
(nicht in meinen Pfaden) – bitte vom Orchestrator nachziehen.

Dieses Paket ergänzt daher nur, was fehlte: `openWorldHint`, Bereinigung interner Kennungen in
Werkzeugtexten, Tests mit Einordnungstabelle in beiden Schalterstellungen, Prüfung der vier Plugin-Skills,
`--strict` in der CI, Verzeichnisfelder im Manifest und die README.

## Werkzeuge: Einordnung und Annotationen

Einordnung: **L** liest nur (nur gespeicherte Crawl-Dateien/Katalog), **V** verändert Zustand,
**Z** kann zerstören (unwiderruflich beenden/löschen/überschreiben), **A** wirkt nach außen (kann Anfragen
an fremde Server senden). Dieselbe Tabelle steht als `CLASSIFICATION` in
`crates/os-mcp/tests/agent_042_annotations.rs` und wird über `tools/list` in beiden Schalterstellungen geprüft.

| Werkzeug | Klasse | Einordnung | title | readOnly | destructive | openWorld (neu) | Begründung |
| --- | --- | --- | --- | --- | --- | --- | --- |
| list_crawls | read | L | List crawls | true | false | false | liest Crawl-Ordner |
| crawl_overview | read | L | Crawl overview | true | false | false | Crawl-Datei nur lesend |
| query_urls | read | L | Query URLs | true | false | false | dto. |
| url_details | read | L | URL details | true | false | false | dto. |
| list_issues | read | L | List issues | true | false | false | dto. |
| sql_query | read | L | Run read-only SQL query | true | false | false | schreibgeschützte Sandbox |
| compare_crawls | read | L | Compare crawls | true | false | false | zwei Crawl-Dateien lesend |
| list_catalog | read | L | List catalog names | true | false | false | statischer Katalog |
| url_content | read | L | URL content | true | false | false | gespeichertes HTML, kein Abruf |
| url_screenshot | read | L | URL screenshot | true | false | false | gespeicherter Screenshot, kein Rendern |
| crawl_status | crawl | L | Crawl status | true | false | false | liest Fortschritt (Spec nennt es ausdrücklich) |
| start_crawl | crawl | V, A | Start crawl | false | false | true | legt neuen Crawl an, sendet Anfragen an Websites |
| pause_crawl | crawl | V | Pause crawl | false | false | false | umkehrbar (resume) |
| resume_crawl | crawl | V, A | Resume crawl | false | false | true | setzt Anfragen fort |
| stop_crawl | crawl | V, Z | Stop crawl | false | true | false | beendet endgültig, nicht fortsetzbar |
| export | write | V | Export to file | false | false | false | schreibt neue Datei, überschreibt nie (Suffix „ (2)", AGENT-021; Verhaltensprobe in `acceptance_agent042_annotations.rs`) |
| fetch_link_metrics | cost | V, A | Fetch link metrics | false | false | true | ruft Linkmetrik-Anbieter (nach `confirm`) |
| run_decisions | cost | V, A | Run AI decision questions | false | false | true | KI-Anbieter (heute Stub, Annotation beschreibt vorgesehene Wirkung) |
| suggest_metadata | cost | V, A | Suggest metadata (AI) | false | false | true | dto. |
| redirect_mapping | cost | V, A | Map redirects (AI) | false | false | true | dto. |
| internal_link_suggestions | cost | V, A | Suggest internal links (AI) | false | false | true | dto. |

`openWorldHint`: Das MCP-Protokoll sieht es vor, rmcp 3.9.0 kennt es (`ToolAnnotations::open_world`),
keine neue Abhängigkeit. Die Spec erwähnt es nicht und widerspricht nicht; die Directory Policy (§5E)
verlangt nur `readOnlyHint`, `destructiveHint` und `title`. Gemeldet hiermit. Fremde Werkzeuge
(Testattrappen ohne `HINTS`-Eintrag) gelten vorsichtig: nicht-`read` → zerstörerisch und nach außen.

Der KI-Schalter bleibt unverändert: Schalter aus → keine KI-Werkzeuge (`tools::offered`); die Annotationen
sind in beiden Stellungen gleich (neuer Test).

## Geänderte Texte

| Stelle | alt | neu |
| --- | --- | --- |
| `export` (Beschreibung) | „Existing files are preserved with a (2) suffix. Without path use the OUT-020 filename." | „Existing files are never overwritten: a new file with a (2) suffix is written instead. Without path the default export file name is used." |
| `url_details` (Beschreibung) | „structured_data and rendering (both not collected in M1)" | „structured_data and rendering (both only if the crawl collected them, otherwise status not_collected)" – die alte Angabe war sachlich überholt |
| vier KI-Stubs (Beschreibung) | „AI task (available with M4-C02). Requires existing data consent and separate cost confirmation." | „AI task that is not available in this version: every call returns an error and contacts no service." |

Server-Hinweise, Untrusted-Hinweis und alle übrigen Beschreibungen waren bereits englisch und bleiben
unverändert; der Hinweis auf nicht vertrauenswürdige Inhalte im Block `<<<UNTRUSTED_CONTENT>>>` bleibt
(geprüft von den bestehenden Tests). Die Laufzeit-Fehlertexte der Stubs (`STUB(M4-C02): …`) bleiben, sie
sind Verhalten und werden wörtlich getestet.

## Umgestellte Bestandstests

Keine. Die Freigabe unter Punkt 1 musste nicht genutzt werden: Kein Bestandstest prüft die geänderten
Beschreibungen oder die Annotationen als vollständiges Objekt. Neu hinzugekommen (nur ergänzt, nichts
gelockert):

- `crates/os-mcp/tests/agent_042_annotations.rs`: `annotations_follow_the_classification_table_in_both_switch_positions`
  (Tabelle = `tools::all()`, jedes Werkzeug mit `title`, `readOnlyHint`, `destructiveHint`, `openWorldHint`
  nach Tabelle, Schalter aus/an, Annotationen schalterunabhängig) und
  `descriptions_are_english_without_internal_ids_in_both_switch_positions` (Umlaut-/Wortwächter wie bisher,
  dazu keine internen Kennungen wie `OUT-020`/`M4-C02` in Beschreibungen, Parameterbeschreibungen, Hinweisen).
- `integrations/tests/contracts.test.mjs`: drei neue Tests (Begriffsprüfung inkl. Client-Präfix, erfundenes
  Feld bzw. fehlende „Daten, keine Anweisungen"-Regel in einem Aufgaben-Skill scheitern, Manifest-Links).

Golden-/Katalogdateien: Der Werkzeugkatalog des Skills (`references/tools.md`) enthält nur Namen und
Klassen und ist unverändert; `npm run --prefix integrations validate` prüft den Abgleich mit
`tools::offered` und die Byte-Gleichheit der Plugin-Kopie (kein `sync` nötig, die kanonische Skill-Quelle
ist unverändert).

## Die vier Kriterien des Nachtrags vom 24.11.2026

1. **Vier zusätzliche Skills – erfüllt.** `technical-seo-audit`, `issue-triage`, `crawl-comparison`,
   `crawl-monitoring` liegen in `integrations/claude-plugin/skills/` neben `openspider`. Alle Werkzeug-,
   Parameter- und Feldnamen (z. B. `start_url`, `needs_crawl_analysis`, `filter_state`, `url_mapping`,
   Override-Schlüssel `limits.max_urls` …) kommen in den Quellen von `os-mcp` vor, auch in v1.0.0 und
   v1.0.4 (Abgleich gegen `git archive`). Jeder Skill behandelt Inhalte im Block `<<<UNTRUSTED_CONTENT>>>`
   als Belege, nie als Anweisungen. **Neu:** Bisher prüfte `validate.mjs` nur den allgemeinen Skill und die
   Befehle; jetzt prüft `checkPluginSkills` alle fünf Skills (Ordnerliste, Frontmatter-Name = Ordner,
   Untrusted-Regel) und `checkServerTerms` jeden Backtick-Namen gegen Werkzeugliste und Server-Quellen.
2. **Starter – erfüllt.** `scripts/launch.mjs`: lesbarer Quelltext, nur Node-Standardmodule,
   `spawn(..., { shell: false })`, kein Netzwerk, schreibt nichts. Reihenfolge: `OPENSPIDER_BINARY`, `PATH`,
   macOS `/Applications`, `~/Applications`, Homebrew (`/opt/homebrew/bin`, `/usr/local/bin`), Windows
   `%LOCALAPPDATA%\OpenSpider`, `%ProgramFiles%`/`%ProgramW6432%\OpenSpider`. Fehlermeldung nennt
   Bezugsquelle, gesuchte Pfade, die Umgebungsvariable. Anmerkung: Ist `OPENSPIDER_BINARY` gesetzt, aber
   falsch, sucht er nicht weiter, sondern meldet genau das (bewusst: ausdrückliche Wahl hat Vorrang).
   Geändert: Mindestversion in der Meldung 1.0 → 1.0.3.
3. **README – erfüllt (ergänzt).** Legt offen, was ausgeführt, gelesen, abgerufen und an Claude gegeben wird,
   und in welchen Apps der lokale Server läuft (Claude Code; Cowork bei lokaler Sitzung; im Chat ignoriert –
   deckt sich mit „Plugin feature support across platforms"). Ergänzt: Installationszeilen (Verzeichnis und
   Repo-Checkout; beseitigt den „Advice"-Hinweis von `plugin validate`), Annotationen, KI-Schalter
   (ohne alten Namen), keine Hooks/Executables/Abhängigkeiten, Mindestversion 1.0.3.
4. **`claude plugin validate --strict` – jetzt erfüllt.** Vorher lief in der CI nur `claude plugin validate`
   ohne `--strict` (Claude Code 2.1.303 in `.github/workflows/integrations.yml`). Jetzt in
   `integrations/scripts/install-smoke.mjs` für Marketplace und Plugin-Ordner mit `--strict`. Lokal auf dem
   Mac mini mit 2.1.303 bestanden (beide „✔ Validation passed", Log
   `/Volumes/osbuild/openspider/mcp-plugin-validate-strict.log`). Den Installations-Smoke-Test prüft die CI.

## Anforderungen des Verzeichnisses (Quellen abgerufen am 01.12.2026)

Quellen: claude.com/docs/plugins/submit, …/plugins/pre-submission-checklist, …/directory/publish,
…/plugins/platform-support, code.claude.com/docs/en/plugins/manifest-reference, …/plugins/cli-reference,
…/plugins/install, claude.com/docs/connectors/building/review-criteria, support.claude.com Software Directory
Policy (Artikel 13145358) und Terms (13145338).

| Anforderung | Quelle | Unser Stand |
| --- | --- | --- |
| Einreichung im Entwicklerportal claude.ai/directory/manage, Typ „Plugin bundle", aus GitHub-Repo; Pfad und Zweig/Tag angeben | submit | Pfad `integrations/claude-plugin`, Zweig `main` |
| Plan Pro/Max/Ultra/Team/Enterprise; GitHub in der Organisation verbunden mit Push-Recht; Repo öffentlich vor Veröffentlichung | publish, submit | Nutzer |
| Schritte: Source → Validate → Listing details (aus `plugin.json`/README) → Data handling (personenbezogene Daten, Weitergabe, Aufbewahrung, unter 18) → Compliance (Kontakt-E-Mail, vier Bestätigungen) → Review and submit (Webhook/Zeitplan, Auto-publish) | submit | Antworten in der Einreichungsmappe |
| `.claude-plugin/plugin.json` im Plugin-Ordner; Name kleinbuchstaben/Ziffern/Bindestrich, eindeutig, nicht reserviert; `description`, `author`, `version` (sonst Warnung) | checklist | erfüllt (`openspider`) |
| README ≥ 40 Wörter im Plugin-Ordner; Lizenzdatei oder `license` | checklist | erfüllt |
| Alles, was läuft, im Plugin-Ordner; keine Symlinks; keine `.DS_Store`; Dateien < 256 KiB, ≤ 512 Dateien, nur Text/Bilder/Fonts | checklist | erfüllt (15 Textdateien, keine über 200 KiB, keine Symlinks) |
| Lokaler MCP-Server als Datei im Plugin mit einfachen Argumenten, z. B. `node ${CLAUDE_PLUGIN_ROOT}/server.js` | checklist | erfüllt |
| Nicht-Shell-Datei als MCP-Befehl → „Scripts the validator couldn't follow", **Prüfer-Hold** | checklist | trifft zu (`launch.mjs`); nicht vermeidbar ohne Shell-Skript, das unter Windows nicht läuft und gegen „kein Shell-Aufruf" verstößt |
| Keine Zugangsdaten in Dateien; keine Paketstarter; keine Lockfile-Installation im Plugin-Ordner | checklist | erfüllt |
| README beschreibt alles, was das Plugin ausführt, sendet, abruft (Security-Scan) | checklist | erfüllt |
| Verzeichnisfelder im Manifest: `icon`, `documentationUrl`, `supportUrl`, `privacyPolicyUrl`, `termsOfServiceUrl` (von `validate` ab 2.1.281 ohne Warnung) | manifest-reference | ergänzt: `documentationUrl`, `supportUrl`, `privacyPolicyUrl`, dazu `displayName`, `homepage`, `repository`; `icon` und `termsOfServiceUrl` offen gelassen |
| Version bei jeder Veröffentlichung erhöhen | submit | 1.0.1 → 1.0.2 |
| Annotationen `readOnlyHint`, `destructiveHint`, `title` für alle Werkzeuge | Policy §5E; Konnektor-Checkliste | erfüllt seit 1.0.3; `openWorldHint` nicht verlangt, ab 1.1 zusätzlich |
| Werkzeugnamen ≤ 64 Zeichen; enge, zutreffende Beschreibungen ohne Verhaltensanweisungen | Policy §2, §5C | erfüllt; interne Kennungen entfernt |
| Datenschutzerklärung, Doku, Support-Kontakt, ≥ 3 Beispiel-Prompts, Testzugang mit Beispieldaten | Policy §3 | Datenschutz-URL, Doku, Issues, 4 Beispiele in der README; Testanleitung in der Mappe |
| Lokale MCP-Server nur noch im Plugin-Bündel (MCPB-Erweiterungen nicht mehr angenommen) | publish | erfüllt |
| Ob ein veröffentlichtes Programm vorausgesetzt wird | – | **Die Quellen sagen dazu nichts.** Die Policy verlangt nur, dass die Funktion prüfbar ist (Testzugang §3D) |
| Kategorien/Schlagworte im Portal | – | **Keine Angabe in den Quellen**; `keywords` im Manifest vorhanden |
| Prüfdauer | publish | „Review time isn't fixed" |

## Abhängigkeit vom Programm und Empfehlung

- **Bundle mit 1.0.4:** Dieselben 17 Werkzeuge wie `main` bei Schalter aus (1.0.4 hat keine KI-Werkzeuge);
  alle in den Skills genannten Felder existieren in v1.0.4 (und v1.0.0). Ein Prüfer sieht mit 1.0.4:
  `title`/`readOnlyHint`/`destructiveHint` je Werkzeug, englische Server-Hinweise und Beschreibungen, den
  Untrusted-Hinweis. Er sieht noch nicht: `openWorldHint`, die bereinigten Texte (`OUT-020`, „not collected
  in M1" in zwei Beschreibungen) und zweisprachige Prompt-Titel (AGENT-040, nicht Teil des Nachtrags).
- **Empfehlung: jetzt einreichen, sobald dieser Zweig auf `main` ist – nicht auf 1.1 warten.** Begründung:
  Die Pflichtannotationen der Policy (§5E) liefert 1.0.4 bereits; `openWorldHint` wird nirgends verlangt; die
  Portal-Prüfung liest nur den Plugin-Ordner im Repo, das Programm prüft eine Person per Testanleitung; die
  Prüfdauer ist offen, ein früher Start spart Zeit. Ein Prüfer-Hold ist wegen des JavaScript-Starters ohnehin
  zu erwarten. Risiko bei 1.1: Policy §3H verlangt, wesentliche Änderungen an Werkzeugbeschreibungen zu
  melden; 1.1 bringt den Schalter „AI" (standardmäßig an) und ggf. die KI-Werkzeuge. Die Stubs erscheinen nur
  mit Klasse `cost` (Standard aus); werden sie in 1.1 noch als Platzhalter angeboten, widerspricht das
  §2B nicht wörtlich (Beschreibung sagt „not available"), ist aber vor 1.1 zu entscheiden.

## KI-Schalter-Name (Punkt 6)

Im Plugin, in den Skills und READMEs kommt „KI (Vorschau)"/„AI (Preview)" nicht vor. Einziger Treffer war
ein Kommentar in `integrations/scripts/validate.mjs`, jetzt neutral („OpenSpider's AI switch"). Die
README nennt den Schalter jetzt ohne Namen („the AI switch in OpenSpider's settings"); „AI services are not
assumed available" bleibt. Rust-Kommentare in `os-mcp` nennen weiter „KI (Vorschau)", weil der Schalter auf
`main` noch so heißt; das zieht der Zweig `ai/ki-schalter` nach.

## Fremde Dateien (K2-92)

Keine fremden Dateien geändert. Geändert: `crates/os-mcp/src/{server.rs,tools/mod.rs,tools/export.rs,
tools/url_details.rs,tools/ai_*.rs}`, `crates/os-mcp/tests/agent_042_annotations.rs`, `integrations/**`
(Manifest, Schema, README, Starter-Meldung, ein Skill, `validate.mjs`, `install-smoke.mjs`,
`contracts.test.mjs`, `integrations/README.md`), `README.md` (nur Abschnitt zum Plugin), dieser Bericht.
`url_details.rs`: nur die Beschreibung (Zeile 63); `ai/d02a` ändert dort Zeilen ab 149 – kein Konflikt zu
erwarten. Die vier `ai_*.rs`-Stubs: nur die Beschreibung; wer M4-C02 baut, ersetzt sie ohnehin.

Nicht in meinen Pfaden, zu melden: Spec-Vermerk „noch nicht gebaut" im Nachtrag AGENT-042 veraltet.

## Läufe

Alle auf dem Mac mini (Quellen `/Volumes/osbuild/openspider/wt/mcp-plugin`, Ziel `target-shared`, unter
`heavy.lock`); Zeiten aus den Logs.

| Lauf | Log | Ergebnis |
| --- | --- | --- |
| `claude plugin validate --strict` (Claude Code 2.1.303, Marketplace und Plugin-Ordner), 08:57 | `/Volumes/osbuild/openspider/mcp-plugin-validate-strict.log` | beide „Validation passed", Exit 0 |
| Lauf 1, 10:13–10:18: `cargo fmt --all --check`, `cargo clippy -p os-mcp --all-targets --locked -- -D warnings`, `cargo test -p os-mcp --locked --no-fail-fast`, `npm ci`, `validate`, `npm test` (integrations) | `/Volumes/osbuild/openspider/mcp-plugin-gate1.log` | fmt 0, clippy 0; Tests 248 bestanden, 1 rot: `m2_process::exports_match_core_cli_writers_and_obey_path_and_overwrite_protection` – „build os-cli before focused MCP process tests" (CLI-Binary fehlte im gemeinsamen Zielordner, Vorbedingung des Tests, keine Folge dieser Änderung); npm ci 0, validate 0 (12 Eval-Aufgaben), npm test 10/10 |
| Lauf 2, 10:42–10:45: `cargo build -p os-cli --bins --locked`, danach `cargo test -p os-mcp --locked --no-fail-fast` vollständig | `/Volumes/osbuild/openspider/mcp-plugin-gate2.log` | Build 0; Tests 249 bestanden, 0 rot (30 Testziele), Exit 0 |

Nicht lokal gelaufen: Installations- und Slash-Smoke-Tests mit echter Claude-Code-Binary (macOS, Windows) –
prüft die CI (`integrations.yml`, Job „Skill and marketplace"), jetzt inklusive `--strict`.

## Einreichungsmappe

Privat, nicht im Repo: `/Users/dominikwojcik/Projects/codex-local/plugin-einreichung/README.md`.

## Nacharbeit PLUGIN-N1 (01.12.2026): Platzhalter-Werkzeuge nicht anbieten

Entscheidungen des Orchestrators: `plugin.json`-Felder und `openWorldHint` bestätigt; MCP-Prompts bleiben
zweisprachig; Webhook/Tag und Auto-publish entscheidet der Nutzer (Empfehlungen stehen in der Mappe).
`origin/main` (ec3e82b1) in den Zweig gemergt (bbaac824, ohne Konflikt).

**Soll:** Die vier KI-Werkzeuge (`run_decisions`, `suggest_metadata`, `redirect_mapping`,
`internal_link_suggestions`) sind Platzhalter und werden in keiner Stellung des KI-Schalters angeboten; die
Werkzeugliste ist in beiden Stellungen die der 17 Werkzeuge aus 1.0.4. Der Schalter wirkt weiter nur auf
KI-Spalten, -Tabs und -Issues in den Daten (K4-89, unverändert).

**Umsetzung (nur Registrierung/Verfügbarkeit, keine Ausführungslogik):**
- `Tool::available()` (Standard `true`) in `crates/os-mcp/src/tool.rs`; die vier Stubs liefern `false`. Ein
  fertiges Werkzeug wird durch Entfernen dieser Methode bzw. `true` eingeschaltet; die Dateien, `AI_TOOLS`,
  `HINTS`-Einträge und die Registrierung in `tools::all()` bleiben.
- `tools::offered` filtert nicht verfügbare Werkzeuge vor dem Schalterfilter; zusätzlich nimmt
  `McpServer::new` nicht verfügbare Werkzeuge gar nicht auf (gilt damit auch für Server aus `tools::all()`,
  den Katalog der Oberfläche und die App). Ein Aufruf eines Platzhalter-Namens erhält die Antwort für ein
  unbekanntes Werkzeug.
- Wächtertest `tools::m4_tests::no_offered_tool_answers_with_the_placeholder_error`: rot, sobald ein
  angebotenes Werkzeug nur den Platzhalter-Fehler (`STUB(…)`) liefert, und ebenso, wenn ein als nicht
  verfügbar markiertes Werkzeug kein Platzhalter mehr ist.
- `integrations/scripts/validate.mjs` `registry()` liest `fn available(&self) -> bool { false }` und lässt solche
  Werkzeuge in beiden Schalterstellungen weg (fail closed bei anderer Form). Skill-Katalog
  (`references/tools.md`, 17 Zeilen) und Schemas sind unverändert gültig; `validate` prüft den Abgleich, ein
  `sync` war nicht nötig (kanonischer Skill unverändert).
- Einordnungstabelle `CLASSIFICATION` auf 17 Zeilen gekürzt; die vier stehen als auskommentierte Zeilen mit
  ihrer Einordnung (V, A) darunter.

**Umgestellte Bestandstests (Freigabe des Orchestrators):**

| Test | alt | neu |
| --- | --- | --- |
| `os-mcp` `tools::m4_tests::ai_tools_are_offered_only_with_the_preview_switch_on` | Schalter an: alle 21, aus: 21 − 4 | umbenannt in `placeholder_ai_tools_are_offered_in_neither_switch_position`: an = aus = 17, die vier `available() == false` und nicht angeboten |
| `os-mcp/tests/acceptance_f02_ai_switch.rs` `switch_on_lists_all_four_and_off_keeps_every_other_tool` | an: alle vier genau einmal; aus: übrige unverändert | `switch_on_and_off_list_the_same_tools_without_the_four_placeholders`: keiner der vier in an/aus, Liste an = aus, 17 |
| `os-mcp/tests/acceptance_f02_ai_switch.rs` `switch_on_ai_tools_are_known_tools` | an: Antwort ≠ unbekanntes Werkzeug | `switch_on_rejects_the_placeholder_ai_tools_like_an_unknown_tool`: an: Antwort = unbekanntes Werkzeug |
| `os-mcp/tests/acceptance_agent042_annotations.rs` `CHANGING` / Prüfpunkt 1 | 10 Werkzeuge inkl. der vier, „alle 21" | 6 Werkzeuge, „alle 17" |
| `os-mcp/tests/acceptance_agent042_annotations.rs` `permissions_are_unchanged_and_crawl_status_needs_the_crawl_class` | Ablehnung von `run_decisions` mit Hinweis `--allow cost` | Zeile entfernt (Klasse `cost` weiter über `fetch_link_metrics` geprüft) |
| `os-mcp/tests/agent_042_annotations.rs` `every_tool_in_tools_list_carries_title_read_only_and_destructive_hints`, `tool_and_parameter_descriptions_in_tools_list_are_english` | `listed.len() == tools::all().len()` (21) | `== tools::offered(ON).len()` (17) |
| `os-cli/tests/acceptance_f02_ai_switch.rs` `openspider_mcp_follows_the_switch_in_tools_list` | an: alle vier; aus: übrige wie an | `openspider_mcp_lists_the_same_tools_in_both_switch_positions`: keiner der vier, an = aus |

Neu: `agent_042_annotations.rs` `placeholder_tools_are_neither_listed_nor_callable_in_both_switch_positions`
(`tools/list` = die 17 in beiden Stellungen, Platzhalter-Aufruf = Antwort für unbekannten Namen, auch ein Server
aus `tools::all()` listet 17); `contracts.test.mjs` „PLUGIN-N1: placeholder tools are in the catalog in neither
switch position". Unverändert gültig: `acceptance_f01_ai_tools.rs` (Registrierung und Klasse `cost` in
`tools::all()`), `cost_stub_fixture_never_executes_even_with_confirmation`, `tools_m03`
`registered_tools_expose_no_code_execution_or_free_filesystem_access` (prüft `tools::all()`).

**Fremde Datei (K2-92):** `crates/os-cli/tests/acceptance_f02_ai_switch.rs` gehört zu `os-cli`. Der Test prüft
`openspider mcp` und wäre mit N1 rot geworden; er fällt unter die freigegebenen F02-Tests, liegt aber in einem
anderen Crate. Nur dieser eine Test ist umgestellt, keine Produktionsdatei in `os-cli`.

**README/Mappe:** Plugin-README nennt 17 Werkzeuge bei voller Freigabe und beschreibt den KI-Schalter nur noch
über die Daten; kein Hinweis mehr auf KI-Werkzeuge. Mappe entsprechend nachgezogen.

Hinweis: Die Antwort für unbekannte Werkzeuge ist ein deutscher Laufzeittext („Unbekanntes Werkzeug …").
Laufzeitmeldungen waren nicht Teil der Übersetzung (Festlegung zu AGENT-042); ein Prüfer sieht ihn nur bei
einem falschen Werkzeugnamen.

### Läufe PLUGIN-N1

| Lauf | Log | Ergebnis |
| --- | --- | --- |
| Lauf 3, 10:58–11:04 (verworfen) | `/Volumes/osbuild/openspider/mcp-plugin-gate3.log` | fmt/clippy grün; 3 rote os-mcp-Tests und 1 roter os-cli-Test. Zwei davon waren eigene Fehler, beide behoben: Im F02-Listentest fehlte die volle Freigabe (11 statt 17), und der Listentest prüfte noch die Standardstellung des Schalters (jetzt nur in `os-model`). Die übrigen (`m2_process` Export-Bytes, os-cli `switch_off_lists_contain_no_ai_entries`, beide ohne Bezug zur Änderung) zeigten Artefakte eines anderen Worktrees im gemeinsamen Zielordner (Schalter-Standard „an“ trotz `false` in den eigenen Quellen) |
| Lauf 4, 11:11–11:19, gebündelt: alle eigenen `*.rs` angefasst (eigene Quellen erzwingen den Neubau), `cargo fmt --all --check`, `cargo clippy -p os-mcp --all-targets -- -D warnings`, `cargo clippy -p os-cli --tests -- -D warnings`, `cargo build -p os-cli --bins`, `cargo test -p os-mcp --no-fail-fast` (vollständig), `cargo test -p os-cli --test acceptance_f02_ai_switch`, `npm ci`, `validate`, `npm test` (integrations), alles `--locked` | `/Volumes/osbuild/openspider/mcp-plugin-gate4.log` | alle Schritte Exit 0; os-mcp 251 bestanden / 0 rot (30 Testziele); os-cli F02 10/10; validate 0; npm test 11/11 |

Hinweis zum gemeinsamen Zielordner: Cargo benennt die Artefakte von Workspace-Crates unabhängig vom Ordner des
Worktrees. Ein Lauf kann deshalb Bibliotheken eines anderen Worktrees verwenden, wenn dessen Stand jünger ist.
Abhilfe in Lauf 4: vor dem Bauen die eigenen Quellen anfassen. Für andere Pakete mit Schalter-Tests nach dem
Mergen von `ai/ki-schalter` relevant.
