# M4-F02b – unabhängige Abnahmetests (Schalter „KI (Vorschau)“ aus auf allen Ausgabewegen)

Stand 30.11.2026, Zweig `ai/f02b-tests` (Basis `8ef33e94`, Integrationsstand mit der Lieferung). Die Tests habe ich nur aus der
Spec geschrieben: 05 UI-004 mit dem Nachtrag vom 29.11.2026 (K4-89, beide [M4]-Kriterien wörtlich) und UI-064, 06 OUT-203,
OUT-212 und OUT-194, 10 AGENT-030, der Paketeintrag `M4-F02b` sowie M4.md Abschnitt 2 (E-2 b) und 7 (K4-89). Produktivcode
habe ich nur gelesen, um Schnittstellen zu finden. Den Bericht des Bauers und seine Tests habe ich nicht gelesen.

**Ergebnis:** 18 Tests (dazu 1 ignorierter Fixture-Generator). Gegen die Lieferung sind 15 grün und 3 rot; die 3 roten sind
Befunde (B1–B3). In der Gegenprobe gegen den Stand vor dem Paket sind alle 18 rot, bis auf einen Regressionswächter
(OUT-203). Einer der roten Tests kompiliert dort nicht, weil eine Schnittstelle fehlt.

## Fixture

- `tests/fixtures/ai/f02b-acceptance/site/` hat den virtuellen Host `f-ai.test` mit drei internen HTML-Seiten (Grundmenge
  „AI Search“). Die `robots.txt` sperrt `GPTBot` für `/intern/` (Auswertung AI-121). Die `llms.txt` hat keine H1, das ergibt
  `Invalid llms.txt`; dazu kommt ein Link auf eine fehlende Seite, das ergibt `llms.txt With Broken Links`.
- `tests/fixtures/ai/f02b-acceptance/crawls/{previous,current}.ospider` sind zwei Crawls dieser Site (`current` hat eine
  Seite mehr). Erzeugt hat sie die echte App bei eingeschaltetem Schalter:
  - Profil mit Crawl-Analyse, `ai.enabled = true` und Segment `Alle`,
  - danach `ai.searchRun` (Zugriff auswerten, llms.txt prüfen) und `crawl.saveAs`,
  - Generator: `cargo test -p os-app --test acceptance_f02b_app -- --ignored regenerate_fixture_crawls`.

  Beide Dateien enthalten den Tab „AI Search“ mit Grundmenge, die llms.txt-Marken und die gespeicherte Auswertung AI-121.
  Jeder Test prüft das zuerst als Vorbedingung.
- `*.ospider` steht in `.gitignore`. Die beiden Dateien sind deshalb wie die übrigen Crawl-Fixtures mit `git add -f`
  aufgenommen (2 × 700 KB). Tests arbeiten nur auf Kopien.
- Zeilen im Tab „AI Suggestions“ enthält die Fixture nicht (das ginge nur mit ai-mock-Läufen). „AI“, „AI Decisions“ und
  „AI Suggestions“ erscheinen trotzdem als Tabs mit Zählern, und sie werden mitgeprüft.

Die Erkennung von KI-Inhalten ist in allen Tests gleich. Treffer ist eine Zeile mit „AI Search“, „AI Decisions“, „AI
Suggestions“ oder „llms.txt“, ein Feld „AI“, „AI:…“ oder „AI /…“, oder ein Dateiname mit `ai_search`, `ai_decisions`,
`ai_suggestions` oder `llms`. Positiv bei Schalter an heißt: „AI Search“ ist enthalten und, wo Issues ausgegeben werden,
auch `Invalid llms.txt`.

## Tests und Ergebnisse

„Aus/an“ ist das Ergebnis gegen die Lieferung, je Test in beiden Schalterstellungen geprüft. „Alter Stand“ ist das Ergebnis
gegen die Produktivdateien von `8efe765b`. Die 19 vom Paket geänderten `src`-Dateien wurden auf dem Mini über den
Lieferstand gelegt, per `git revert --no-commit` der sieben Produktiv-Commits des Pakets in einem Wegwerf-Worktree. Danach
wurde der Lieferstand wiederhergestellt (rsync + touch) und erneut gelaufen.

| Weg | Test (Datei::Funktion) | Spec | Lieferung aus / an | Alter Stand |
|---|---|---|---|---|
| CLI | `os-cli/tests/acceptance_f02b_cli.rs::crawl_overview_and_all_issues_follow_the_switch` – `--save-report "Crawl Overview"` und `--bulk-export "Issues:All Issues"`, aus → an → aus an derselben Datei, KI-Daten unverändert | UI-004 [M4] (Kriterium CLI, wörtlich) | grün / grün | rot (KI bei aus) |
| CLI | `…::sidebar_reports_follow_the_switch` – „Sidebar:Overview“, „Sidebar:Issues“, „Sidebar:Segments“ | UI-004 [M4] | grün / grün | rot |
| CLI | `…::export_preset_follows_the_switch` – `--export-preset` (Stapel) | UI-004 [M4] | grün / grün | rot |
| CLI | `…::segment_exports_follow_the_switch` – `--segment Alle` und `--segment all` | UI-004 [M4] | grün / grün | rot |
| CLI | `…::crawl_comparison_overview_follows_the_switch` – `--crawl-comparison` mit „Crawl Overview“ | UI-004 [M4] | grün / grün | rot |
| CLI | `…::crawl_comparison_sidebar_reports_follow_the_switch` – Vergleich mit „Sidebar:Overview“ und „Sidebar:Issues“, auch `--segment all` | UI-004 [M4] (Punkt 6) | **rot (B1)** / grün | rot |
| CLI | `…::ai_names_are_unknown_when_off_and_valid_when_on` – `--export-tabs "AI Search:All"`, `"AI Search:Invalid llms.txt"`, `--save-report "AI:AI Crawler Access"`, `--export-custom-summary "AI Search:All"`: Exit 2, Meldung „unknown“, kein KI-Name in Vorschlag/Liste, keine Datei; bei an ist der Tab-Export gültig | OUT-203, UI-004 [M4] | grün / grün | **grün – Regressionswächter** (OUT-203 kam schon mit F02) |
| CLI ↔ MCP | `…::mcp_export_equals_the_cli_report_bytewise_in_both_switch_states` – `openspider mcp --allow write`, `export` „Crawl Overview“ gegen `--save-report`, byteweise gleich, ein Server aus → an → aus | UI-004 [M4] | grün / grün | rot |
| Geplante Aufgabe | `os-cli/tests/acceptance_f02b_tasks.rs::time_series_and_task_exports_follow_the_switch` – Zeitreihe mit `AI Search:All` und geplanter Export „Crawl Overview“ | UI-004 [M4], OUT-212 [P2] | grün / grün | rot (aus: Zahl 1 statt leerer Zelle) |
| Geplante Aufgabe | `…::completion_mail_with_auto_compare_follows_the_switch_at_send_time` – Abschlussmail mit Auto-Vergleich (SMTP-Mock), Crawl bei an, Mail bei an bzw. aus | UI-004 [M4] | grün / grün | rot |
| MCP (STDIO) | `os-mcp/tests/acceptance_f02b_mcp.rs::tools_follow_the_switch_off_and_on` – `crawl_overview`, `list_issues`, `url_details`, `export`, `query_urls` mit „AI Search“ → „Unbekannter Tab“ | UI-004 [M4] (Kriterium MCP, wörtlich) | grün / grün | rot |
| MCP (STDIO) | `…::running_server_follows_the_switch_without_restart_and_leaves_the_file_unchanged` – aus → an → aus ohne Neustart, Crawl-Dateien byteweise gleich | UI-004 [M4] | grün / grün | rot |
| MCP (STDIO) | `…::list_catalog_names_no_ai_tab_when_off` – `kind: tabs` und Fehlermeldung bei `kind: columns` ohne `tab` | UI-004 [M4] (Punkt 6) | **rot (B2)** | rot |
| MCP (im Prozess) | `os-mcp/tests/acceptance_f02b_mcp_tools.rs::compare_crawls_follows_the_switch_at_call_time` – `ToolContext::for_server` mit Schalterquelle, aus → an → aus | UI-004 [M4] | grün / grün | rot (kompiliert nicht: `ToolContext::for_server` fehlt) |
| App | `os-app/tests/acceptance_f02b_app.rs::export_multi_follows_the_switch_off_on_off_without_restart` – Crawl Overview, All Issues, Sidebar:Overview/Issues, Internal:All; KI-Daten unverändert | UI-004 [M4] | grün / grün | rot |
| App ↔ CLI | `…::app_and_cli_reports_are_byte_identical_in_both_switch_states` – `export.report` „Crawl Overview“ gegen `os_cli::main_entry --load-crawl` | UI-004 [M4] | grün / grün | rot (aus: App gefiltert, CLI nicht) |
| App (MCP der App) | `…::in_app_mcp_follows_the_switch_at_call_time` – `os_app::mcp::server`, `settings.set` aus → an → aus | UI-004 [M4], AGENT-030 | grün / grün | rot |
| App | `…::app_comparison_overview_and_issues_follow_the_switch` – `compare.open` und `sidebar.overview {comparison: true}` | UI-004 [M4] (Punkt 6) | **rot (B3)** / grün | rot |
| – | `…::regenerate_fixture_crawls` (ignoriert, Generator) | – | – | – |

Clippy (`-p os-app -p os-cli -p os-mcp --all-targets --locked -- -D warnings`) und `cargo fmt --all --check` sind beim
Lieferstand grün.

## Befunde

- **B1 – Kommandozeile, Vergleichsmodus:** Bei `--crawl-comparison` und Schalter aus listen „Sidebar:Overview“ und
  „Sidebar:Issues“ die KI-Tabs „AI“, „AI Decisions“, „AI Suggestions“ und „AI Search“ mit ihren Filtern auf, dazu die Issues
  `AI Search: Invalid llms.txt` und `AI Search: llms.txt With Broken Links`; mit `--segment all` ebenso.
  - Weg nach dem Code: `os-cli/src/exec.rs` `comparison_export` → `os-export/src/compare.rs:796`
    `save_report_with_options` → `os-export/src/reports/mod.rs:70` (`configured_for_file` ohne Filter). Mit Segment geht es
    über `os-export/src/compare.rs:845` → `os-export/src/segment.rs:436` (`AiTabs::Show`).
  - Nur „Crawl Overview“ und „Crawl Changes“ beachten den Schalter.
- **B2 – MCP `list_catalog`:** Mit `{"kind":"columns"}` ohne `tab` nennt die Fehlermeldung bei Schalter aus alle Tabs, auch
  „AI, AI Decisions, AI Suggestions, AI Search“ (`os-mcp/src/tools/list_catalog.rs:100`), mit und ohne `crawl_id`. Die Liste
  bei `kind: tabs` ist dagegen gefiltert. `list_catalog` lag nicht im `owns` des Pakets.
- **B3 – App, Vergleichsmodus:** `sidebar.overview` mit `comparison: true` liefert bei Schalter aus in `comparison.issues`
  die Issues von „AI Search“ (`Invalid llms.txt`, `llms.txt With Broken Links`). In `os-app/src/commands/compare/ui.rs:36`
  werden nur die Übersichtszeilen gefiltert. `Comparison::overview` blendet KI-Tabs von sich aus nur aus, wenn der Crawl
  `ai.enabled = false` hat. Das Paket sollte nach seinen `prompt_notes` (4) nichts in `os-app/src/commands/**` ändern; nach
  E-2 b („keine KI-Oberfläche“) und K4-89 ist das trotzdem eine sichtbare KI-Ausgabe.

## Vollständigkeit (Punkt 6): Stellen, die eine Tab-Liste selbst bilden

Die Liste stammt aus `grep` nach `configured_for_file`, `tabs::configured(` und `tabs::all()` im Produktivcode, verfolgt bis
zum Ausgabeweg. Die Zeilennummern gelten für den Stand `8ef33e94`. Die Wege, die über die gemeinsame Filterfunktion laufen
(`tabs::without_ai`, `AiTabs`, `Comparison::hide_ai_tabs`, in der App `ai_preview::visible_tabs`/`shows_name`, im MCP
`ctx.ai_preview`), sind unten nicht einzeln aufgeführt.

**Ohne Filter, Ausgabe nach außen:**

| Datei:Zeile | Weg | Test |
|---|---|---|
| `os-export/src/reports/mod.rs:70` über `os-export/src/compare.rs:796`/`:845`, `os-export/src/segment.rs:436` (`AiTabs::Show`) | CLI-Vergleich, Reports außer „Crawl Overview“/„Crawl Changes“ | `crawl_comparison_sidebar_reports_follow_the_switch` – rot (B1) |
| `os-mcp/src/tools/list_catalog.rs:77`/`:100` | MCP `list_catalog`, Fehlermeldung `tab required` | `list_catalog_names_no_ai_tab_when_off` – rot (B2) |
| `os-app/src/commands/compare/ui.rs:36` (`a.comparison.issues`) | App `sidebar.overview {comparison:true}` | `app_comparison_overview_and_issues_follow_the_switch` – rot (B3) |
| `os-analyze/src/segments/stats.rs:40` | App `sidebar.segments` (Issue-Zähler je Klasse) | ohne Test – nicht belegbar: Die Zähler zählen URLs mit mindestens einem Issue je Klasse, und in der Fixture hat jede URL schon andere Issues jeder Klasse. Ein Test, der dort immer grün wäre, bewiese nichts. Einschätzung: Ausgabe nach außen, unbestätigt. |
| `os-analyze/src/mail_completion.rs:23-24` (`views::filter_counts` über alle Tabs) über `os-cli/src/mail.rs:43`/`:73` und `os-app/src/commands/mail.rs:400` | Abschlussmail von CLI-Crawls (globale Einstellung) und App-Crawls | ohne Test. Sichtbar wäre das nur mit llms.txt-Marken in der Datei bei Schalter aus. Ein CLI-Crawl bei aus setzt keine Marken, und `--load-crawl` sendet keine Mail; erreichbar wäre es über `--resume` eines in der App ausgewerteten Crawls oder einen Schalterwechsel während eines App-Crawls. Aufwand nicht vertretbar. Einschätzung: Ausgabe nach außen. |
| `os-app/src/commands/export_summary.rs:138`; `target_gsheet::stage_batch` (`AiTabs::Show`) | App `export.customSummary` und `export.sheets` (Google Sheets) | ohne Test (kein Drive-Stub). Einschätzung: Ausgabe nach außen. |

**Ohne Filter, interne Daten** (Namensauflösung nach vorheriger Abweisung nach OUT-203, eine einzelne bekannte Nicht-KI-Ansicht,
Spaltenauflösung oder Fortschritt):

- `os-mcp/src/tools/url_details.rs:611` (nur Internal/External)
- `os-export/src/reports/prereq.rs:29` (KI-Filter warten nie)
- `os-export/src/pipeline.rs:458`/`:640` (kein Produktivaufrufer gefunden), `:1311` (Zeilensumme), `:1368`
- `os-export/src/tab_export.rs:58`/`:105`/`:235`
- `os-export/src/catalog/mod.rs:93`/`:139`
- `os-export/src/catalog/bulk_issues.rs:142` (kein Produktivaufrufer gefunden)
- `os-export/src/catalog/bulk_generic.rs:30`/`:117`
- `os-export/src/reports/overview.rs:426`
- `os-analyze/src/details/mod.rs:215`
- `os-analyze/src/views.rs:242`/`:257`/`:284`/`:312`
- `os-analyze/src/views/facts.rs:167`/`:256` (Aufrufer filtern)
- `os-analyze/src/views/session/mod.rs:305`/`:458`/`:693`
- `os-analyze/src/search/view.rs:249`, `os-analyze/src/search/eval.rs:355`
- `os-analyze/src/segments/rules.rs:40`/`:343`/`:404`
- `os-analyze/src/compare/change/auto.rs:129` (Tabelle `classes` der Vergleichsdatei, von keinem Ausgabeweg gelesen)
- `os-cli/src/google.rs:169`
- `os-app/src/commands/sidebar/counts.rs:370` (Aufrufer filtern)
- `os-app/src/commands/export.rs:551`/`:669`

**Grenzfälle** (liefern einen KI-Tab nur, wenn er ausdrücklich angefragt wird, siehe Unklarheit U5):

- `os-app/src/commands/catalog.rs:335`/`:349` (`catalog.columns`)
- `os-app/src/commands/export.rs:348` (`export.suggestName`), `:416` (`export.view`)
- `os-app/src/commands/compare/ui.rs:130`
- `os-app/src/commands/view.rs:695`, `os-app/src/views/mod.rs:403`
- `os-app/src/commands/sidebar.rs:421` (`sidebar.issueExplain`)
- App-Exporte mit ausdrücklichem KI-Bulk-Namen, z. B. `export.bulk`/`export.multi` mit „AI Suggestions:All Suggestions“ –
  sie werden bei Schalter aus nicht abgewiesen (`os-app/src/commands/export.rs` `named`, `export_multi.rs`)

Die Klassifizierung der Stellen hat ein Unteragent geliefert, der nur gelesen hat. B1–B3 sind durch Tests belegt; die übrigen
Einschätzungen sind Code-Lesart.

## Unklarheiten

- **U1 – Werkzeugliste bei Schalterwechsel:** Laut Auftrag wird die Werkzeugliste nur beim Start bestimmt. Diese Festlegung
  habe ich in 10 AGENT-030 nicht gefunden; dort steht nur „Schalter aus → `tools/list` ohne die vier KI-Werkzeuge“.
  `tools/list` nach einem Wechsel im laufenden Server habe ich deshalb nicht geprüft. Nebenbefund nach dem Code: Das Angebot
  und `list_catalog` (`shows(ai,…)` mit `ai` vom Start) bleiben beim Startstand, die übrigen Werkzeuge folgen dem Schalter
  beim Aufruf.
- **U2 – Byte-Gleichheit App ↔ CLI und MCP ↔ CLI:** Kein ausdrückliches Kriterium; abgeleitet aus „gilt für jede Ausgabe“ und
  dem Auftrag. Geprüft, grün.
- **U3 – Gespeicherte Aufgabe mit KI-Kennzahl bei Schalter aus:** Die Spec sagt nicht ausdrücklich, ob die Kennzahl als „nicht
  mehr befüllt“ nach OUT-212 [P2] gilt oder als unbekannter Name nach OUT-203 (Abbruch). Geprüft habe ich die Auslegung des
  Auftrags: leere Zelle, Hinweis `metric 'AI Search:All' is no longer populated`, „Completed with warnings“, kein Abbruch.
- **U4 – „Die Daten in der Datei bleiben unverändert“:** Beim MCP habe ich die Datei byteweise geprüft. Bei der CLI
  (`--load-crawl`) habe ich auf Datenebene verglichen (gespeicherte llms.txt-Prüfung und Auswertung AI-121 gleich, nach dem
  Einschalten wieder sichtbar), weil die CLI beim Laden Metadaten schreiben darf.
- **U5 – Grenzfälle der App:** Ob K4-89 die App-Commands meint, die einen KI-Tab nur auf ausdrückliche Anfrage liefern (Liste
  oben), legt die Spec nicht fest. OUT-203 regelt ausdrückliche Namen nur für die Kommandozeile. Ob die App einen
  ausdrücklichen KI-Bulk-Namen bei Schalter aus abweisen muss, ist ebenfalls offen (E-2 b sagt nur „keine KI-Oberfläche“).
- **U6 – Rohes SQL im MCP:** `sql_query` und die Ressource `openspider://schema` machen `ai_*`-Tabellen und `view_cache`
  lesbar. Ob K4-89 rohes SQL meint, ist eine Spec-Frage.
- **U7 – Kürzung bei `compare_crawls` über STDIO:** Über STDIO schneidet die Kürzung bei 50 000 Zeichen die KI-Tabs (letzte
  Tabs der Reihenfolge) ab. Ein Fehlen wäre dort kein Beleg; deshalb läuft `compare_crawls` im Prozess.

## Nicht geprüft

- Zeilen im Tab „AI Suggestions“ (das bräuchte ai-mock), „AI Decisions“ mit Inhalt (kommt mit D02a)
- `--project-crawl-comparison`/`--compare-with-previous`, `--single-workbook`, XLSX
- `--run-task` über das Binary: geprüft über `run_in` im Prozess, denselben Einstieg, mit `OPENSPIDER_HOME`
- Abschlussmails ohne Aufgabe, also global für die CLI und für die App; Google-Sheets-Wege (siehe Punkt 6)
- In-App-MCP über HTTP: geprüft über `McpServer::call` des Servers der App
- Windows und Linux; die Tests sind plattformneutral geschrieben, gelaufen sind sie nur auf macOS (Mac mini)

## Gelesene fremde Dateien

| Datei | Zweck |
|---|---|
| `docs/spec/05-ui.md` (UI-004, UI-064), `06-output-ops.md` (OUT-194, OUT-203, OUT-209 … OUT-213), `08-ai.md` (AI-123), `10-agent-interface.md` (AGENT-030, Ausschnitte) | Erwartungen |
| `docs/plan/M4-packages.json` (M4-F02b), `docs/plan/M4.md` (Abschnitt 2 und 7, K4-89), `docs/plan/M4-reports/w5-offene-fragen.md` (Abschnitt L, K4-89) | Umfang und Entscheidungen |
| `crates/os-app/tests/acceptance_s02_support/mod.rs`, `acceptance_s02b_support/mod.rs` | benutzt (unverändert): App, Crawl, `ai.searchRun`, `settings.set`, CSV |
| `crates/os-app/tests/acceptance_s02b_cli.rs`, `acceptance_s02b_analysis.rs` (Ausschnitt) | Technik: CLI im Prozess, Crawl-Analyse abwarten |
| `crates/os-cli/tests/common/mod.rs` | benutzt (unverändert): `Env`, Binary-Aufruf, CSV |
| `crates/os-cli/tests/acceptance_s02b_cli_report.rs`, `run_task_inproc.rs`, `b4_startfix_mail.rs`, `m2_l01.rs`, `segment_load.rs`, `m2_l02_compare.rs` (Ausschnitt) | Technik: Schalter in den Einstellungen, `run_in`, `SeriesSink`, SMTP-Mock, Preset, Segment, Vergleich |
| `crates/os-mcp/tests/acceptance_f02_ai_switch.rs` | Technik: STDIO-Sitzung |
| `tests/fixtures/out-m2-cli/exports.ospreset`, `tests/fixtures/ai/s02b-acceptance/site/` (Aufbau) | Format von Preset und Virtual Hosts |
| Produktivcode (nur Schnittstellen): `os-cli/src/{args,plan,exec,run_task,registry,mail,lib}.rs`, `os-analyze/src/{tabs/mod,tabs/ai_search,compare/mod,compare/change/{notification,mail_hooks},ai_search/mod}.rs`, `os-export/src/{compare,pipeline,segment,reports/mod,reports/overview,catalog/bulk_issues}.rs`, `os-mcp/src/{cli,tool,server,tools/{common,export,compare_crawls,query_urls,url_details,list_catalog}}.rs`, `os-app/src/{mcp/mod,commands/{export_multi,compare/ui,sidebar,segment}}.rs`, DTOs in `os-app/src/dto/` | Schnittstellen und Diffs `8efe765b..HEAD` |

Nicht gelesen: `docs/plan/M4-reports/f02b.md`, `crates/os-cli/tests/ai_preview_exports*.rs`,
`crates/os-mcp/tests/ai_preview_tools*.rs`, `crates/os-analyze/tests/ai_preview_tabs*.rs`,
`crates/os-app/tests/ai_preview_export_multi*.rs`, `crates/os-mcp/tests/m2_process.rs`, das Testmodul in
`crates/os-app/src/mcp/mod.rs`.

## Läufe (Mac mini, Baum `wt/ai-d03`, unter `heavy.lock`)

Logs liegen unter `/Volumes/osbuild/openspider/`:

| Log | Lauf |
|---|---|
| `ai-f02b-tests-run1.log` | Fixture erzeugt |
| `ai-f02b-tests-run2.log`, `ai-f02b-tests-run3.log`, `ai-f02b-tests-run4.log` | Lieferstand |
| `ai-f02b-tests-gegen1.log` | Gegenprobe |
| `ai-f02b-tests-run5.log` | Endlauf aller Tests |
| `ai-f02b-tests-run6.log` | Clippy und fmt grün, Aufgaben-Tests nach der Clippy-Korrektur erneut grün |

Vor dem ersten Lauf waren nur 48 GB frei. Nach `prune-dup-exes.py` waren es 111 GB.
