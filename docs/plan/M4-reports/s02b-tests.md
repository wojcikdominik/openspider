# M4-S02b – Unabhängige Abnahmetests (Bericht)

- **Paket:** M4-S02b (nur die neuen Teile): K4-76 (Issues von AI-123, UI-064 [M4]), K4-77 (Tab „AI Search“), K4-80
  AI-121-Teil (Auswertung in der Crawl-Analyse), K4-79/K4-88 (Voraussetzung des Reports `AI:AI Crawler Access`, OUT-194),
  K4-84/K4-85 (Auslegungen, soweit berührt), K4-87 (`Blocked %` bei leerer Grundmenge), Schalter „KI (Vorschau)“ (E-2 b,
  UI-004). Dazu der Zusatz K4-91 des Orchestrators (mehrere interne Hosts, Weiterleitung der llms.txt).
- **Zweig:** `ai/s02b-tests` auf der Lieferung `ai/s02b` (`b19f48ee`).
- **Vorgehen:** Erwartungen nur aus `docs/spec/08-ai.md` (AI-121, AI-123 mit Nachträgen 25.11./29.11.2026),
  `05-ui.md` (UI-004, UI-064 mit K4-76), `06-output-ops.md` (OUT-112, OUT-194 mit K4-79/K4-88), `docs/plan/M4.md`
  (E-2 b, E20), `M4-packages.json` (Eintrag M4-S02b) und `w5-offene-fragen.md` Abschnitt K. Bauer-Berichte
  (`s02.md`, `s02b.md`) und Bauer-Tests nicht gelesen. Produktivcode nur für Schnittstellen gelesen.
- **Eigene Fixture:** `tests/fixtures/ai/s02b-acceptance/site/` (virtuelle Hosts `b-*.test`, Routen in
  `scenario.toml`; Beschreibung im Kopf der Datei). Das Bild ist eine Kopie aus `tests/fixtures/ai/s02-acceptance/`.
- **Technik:** `acceptance_s02_support` (erste Abnahme) unverändert mitbenutzt, eigene Hilfen in
  `crates/os-app/tests/acceptance_s02b_support/`. Die Kommandozeile mit in der App gespeicherter Datei läuft im Prozess
  über `os_cli::main_entry` (os-cli ist schon Dev-Abhängigkeit von os-app; keine Manifest-Änderung); den Wortlaut der
  Warnung prüft ein Test am echten Binary in `os-cli`.

## Testzahlen (Endstand Lauf 2)

| Crate / Testziel | grün | rot |
|---|---|---|
| os-analyze `acceptance_s02b_catalog` | 2 | 0 |
| os-app `acceptance_s02b_tab` | 7 | 0 |
| os-app `acceptance_s02b_analysis` | 7 | 0 |
| os-app `acceptance_s02b_cli` | 1 | 0 |
| os-cli `acceptance_s02b_cli_report` | 1 | 0 |
| **gesamt** | **18** | **0** |

`cargo fmt --all --check` grün; `cargo clippy -p os-app -p os-analyze -p os-cli --all-targets --locked -- -D warnings`
grün (Lauf 2).

## Test → Spec → Ergebnis

| Test (Datei › Funktion) | Spec-ID / Klärung | Ergebnis |
|---|---|---|
| catalog › `ai_search_category_has_exactly_the_two_ai_123_entries` | UI-064 [M4] (K4-76), AI-123 Ausgabe: genau 2 Einträge, Typ/Priorität/Codes, `Missing llms.txt` kein Issue | grün |
| catalog › `both_entries_have_german_and_english_texts_and_a_doc_page` | UI-064 [M4] (K4-76), UI-065: Texte de/en nicht leer und verschieden, Seite `docs/issues/<doc_key>.md` | grün |
| tab › `population_columns_and_missing_row_is_the_homepage` | AI-123 K4-77: Grundmenge (ohne 301, Bild, Textdatei, extern), Spalten, ohne Prüfung keine Treffer, `Missing llms.txt` = 1 Zeile (Startseite), Zählwerte = Zeilen, kein Issue | grün |
| tab › `redirecting_homepage_gives_one_invalid_row_that_is_not_the_homepage` | AI-123 K4-77 Kriterium (301-Startseite): 1 Zeile, nicht `/`, kleinste Kennung; Issue `Invalid llms.txt` (Warning, Low) mit 1 URL | grün |
| tab › `broken_and_non_indexable_links_give_host_rows_and_one_issue` | AI-123 Kriterium 4, K4-77/K4-84 (4)/K4-85: Host-Zeile in beiden Link-Filtern, Issue (Issue, Low) mit 1 URL, Einzelabruf nicht im Crawl | grün |
| tab › `valid_file_gives_no_hits` | AI-123 K4-77: gültige Datei → vier Filter leer, „All“ = Grundmenge | grün |
| tab › `several_internal_hosts_get_their_own_check_rows_and_report_rows` | K4-91 (1), AI-123 K4-77, AI-121: je Host Prüfung und Host-Zeile (2 Zeilen, Issue 2 URLs), Host nur mit Bild nur im Bereich „llms.txt“, Report-Zeilen je Host und Token | grün |
| tab › `redirected_llms_txt_is_followed` | K4-91 (2), AI-123 Kriterium 5: Weiterleitung im selben Origin gefolgt; Auflösung relativer Links protokolliert | grün (Beobachtung U-2) |
| tab › `switch_off_hides_ai_search_issues_everywhere_and_on_brings_them_back` | E-2 b, UI-064 [M4], UI-004: Schalter aus → nichts in Issues, Übersicht, Filterzählern, Issues-Export, Panel-Export (Übersicht), Bulk „Issues:All Issues“, „Crawl Overview“, obwohl Marken in der Datei; wieder an → wie vorher | grün |
| analysis › `crawl_analysis_evaluates_access_without_button_and_without_requests` | AI-121 [M4] K4-80 Kriterium 1, OUT-194 [M4]: Werte nach Crawl-Analyse ohne Knopf, Standardauswahl, Report ohne Warnung mit Zeilen, Request-Log = Crawl mit `analysis.ai_search = false`; Teilschritt aus → keine Auswertung | grün |
| analysis › `switch_off_or_step_off_gives_no_evaluation_and_the_report_warns` | AI-121 [M4] K4-80 Kriterium 2, OUT-194 [M4] K4-79/K4-88, OUT-112: Schalter aus/Teilschritt aus → keine Auswertung; Menüeintrag mit Warnung im Wortlaut; direkter Export ohne Datenzeile | grün (nach Testkorrektur, siehe U-1) |
| analysis › `stored_evaluation_survives_switch_off_and_exports` | AI-121 [M4] K4-80 Kriterium 2: Auswertung überlebt Schalter aus + Exporte | grün |
| analysis › `crawl_analysis_uses_the_last_saved_token_selection` | AI-121 [M4] K4-80: zuletzt gewählte Tokens, erneute Analyse nach geänderter Auswahl, zurück zur Standardauswahl | grün |
| analysis › `robots_error_with_block_host_is_100_percent_on_every_path` | AI-121 [M4] K4-87 Kriterium: `robots.txt Error`, `false`, `0`, `100.00`, nur robots.txt abgerufen; automatisch, im Report, über „Zugriff auswerten“ | grün |
| analysis › `robots_error_with_allow_all_is_zero_percent` | AI-121 [M4] K4-87: „Alles erlauben“ → `0.00` mit und ohne Grundmenge | grün |
| analysis › `empty_base_set_is_zero_percent_in_all_other_cases` | AI-121 [M4] K4-87: `Disallow: /` für `*` und `No robots.txt` ohne Grundmenge → `0.00` | grün |
| cli (os-app) › `load_crawl_reads_the_app_evaluation_and_warns_without_it` | OUT-194 [M4] K4-88 Kriterium 2: `--load-crawl` einer in der App ausgewerteten Datei → Zeilen wie in der App, Exit 0 mit `--strict`, kein Request; K4-80 Auflage: `ensure_analysis` der CLI löscht die Auswertung nicht; ohne Auswertung Kopfzeile, Exit 0 bzw. 4 mit `--strict` | grün |
| cli (os-cli) › `cli_crawl_without_evaluation_warns_and_writes_only_the_header` | OUT-194 [M4] K4-79/K4-88 Kriterium 1: echter CLI-Crawl, Warnung im Wortlaut auf stderr, `ai_ai_crawler_access.csv` nur Kopfzeile, Exit 0 / 4 mit `--strict` | grün |

## Befunde

Keine Befunde gegen die Lieferung. Der Befund B-1 der ersten Abnahme (K4-87) ist auf allen drei Wegen behoben.

## Unklarheiten

1. **U-1 – Form der Voraussetzung in der App (OUT-194 K4-79/K4-88 gegen OUT-112).** OUT-194 nennt als
   Voraussetzungsregel „Warnung …, Datei nur mit Kopfzeile“ und K4-88 „auf jedem Weg (App, Kommandozeile,
   Exportstapel)“; OUT-112 verlangt für die App einen Hinweis im Menü „statt kommentarlos leere Dateien zu erzeugen“.
   Beobachtet (Lauf 1): Der Menüeintrag ist deaktiviert mit `disabledReason` = Warnung im Wortlaut; ein direkter
   `export.report` wird mit `Unsupported`/`err-export-unavailable` abgewiesen (Argument `reason` = Wortlaut), es
   entsteht keine Datei. Mein Test verlangte zuerst eine Datei mit Kopfzeile (rot in Lauf 1); weil die Spec die Form in
   der App nicht festlegt, prüft er jetzt „keine Datenzeile; Abweisung nur mit dem Wortlaut“. Bitte klarstellen, ob die
   App bei direktem Export die Kopfzeilen-Datei schreiben soll.
2. **U-2 – Datei-URL nach Weiterleitung der llms.txt (K4-91 (2)).** Beobachtet: `/llms.txt` → 301 →
   `/docs/llms-datei.txt`; der relative Link `seite.html` wird zu `http://b-llmsredir.test/docs/seite.html` aufgelöst,
   also gegen die **endgültige** URL; `statusCode` im Bereich ist `200` (der Status der endgültigen Antwort, nicht 301).
   Die Spec legt beides nicht fest.
3. **U-3 – Schalter aus und erneute Crawl-Analyse.** K4-80 sagt „Schalter aus → keine Auswertung“ und „ein späterer
   Export vor erneuter Analyse verwirft eine gespeicherte Auswertung nicht“; ob eine **Analyse** mit Schalter aus (Teilschritt
   übersprungen) eine früher gespeicherte Auswertung behalten oder verwerfen soll, ist offen. Nicht geprüft.
4. **U-4 – Grundmenge und 301.** Dass eine Weiterleitung nicht zur Grundmenge „gecrawlte interne HTML-URLs“ gehört, ist
   aus dem K4-77-Kriterium („Startseite mit 301 … nicht die Startseite“) abgeleitet; die Spec sagt nicht ausdrücklich,
   welche Antworten (3xx, 4xx mit HTML-Körper) „HTML-URLs“ sind. Getestet: 301 ausgeschlossen; 4xx-HTML nicht geprüft.
5. **U-5 – Host nur mit Ressourcen.** „Für jeden internen Host“ (AI-123) gilt auch für einen internen Host ohne HTML-URL
   (`img.b-multi.test`): beobachtet und getestet wird, dass er im Bereich „llms.txt“ mit 404 steht und keine Filterzeile
   bekommt (K4-77 „nur im Bereich llms.txt“). Ob er im Report „AI Crawler Access“ Zeilen haben muss, prüft der Test nicht.

## Nicht geprüft

- Internal-Spalten `AI Search Bots Blocked`, `AI Training Bots Blocked`, `AI User Fetchers Blocked` (K4-80 Kriterium 1
  nennt sie; gehören zu M4-D02a).
- Exportstapel (K4-88 „auf jedem Weg … Exportstapel“) und `os_export::save_report` direkt: geprüft sind App
  (`export.report`, `export.catalog`) und Kommandozeile.
- CLI-Wortlaut der Warnung beim `--load-crawl` ohne Auswertung: im Prozess ist stderr nicht lesbar; der Wortlaut ist am
  Binary nach einem CLI-Crawl geprüft, beim Laden nur über die Exit-Codes 0/4.
- Ein echter Binary-Lauf mit in der App ausgewerteter Datei: os-cli hängt nicht an os-app; ersatzweise im Prozess.
- Oberfläche (Leerzustände der KI-Suche, Playwright): nicht Teil dieser Abnahme.
- Weiterleitung der llms.txt auf einen anderen Origin (bekannte Grenze 1.1, laut Auftrag nicht testen); Rate-Limit.
- AI-123-Teil von K4-80 (Entscheidung des Nutzers offen).

## Läufe (Mac mini, unter `heavy.lock`, Baum `wt/ai-s02`)

| Lauf | Log | Ergebnis |
|---|---|---|
| 1 | `/Volumes/osbuild/openspider/ai-s02b-tests-run1.log` | 17 grün, 1 rot (`switch_off_or_step_off_…`: Erwartung „Datei nur mit Kopfzeile“ in der App, siehe U-1) |
| 2 | `/Volumes/osbuild/openspider/ai-s02b-tests-run2.log` | 18 grün; fmt und Clippy grün |

## Gelesene fremde Dateien

| Datei | Zweck |
|---|---|
| `CLAUDE.md`, `docs/plan/M4.md` (2, E-2 b, E20), `docs/plan/M4-packages.json` (M4-S02b), `docs/plan/M4-reports/w5-offene-fragen.md` (K) | Auftrag, Regeln |
| `docs/spec/08-ai.md` (AI-121, AI-122, AI-123), `05-ui.md` (UI-004, UI-064), `06-output-ops.md` (OUT-112, OUT-194) | Erwartungen |
| `docs/plan/M4-reports/s02-tests.md`, `crates/os-app/tests/acceptance_s02_*.rs`, `acceptance_s02_support/`, `crates/os-analyze/tests/acceptance_s02_llms_format.rs`, `tests/fixtures/ai/s02-acceptance/` | Technik der ersten Abnahme |
| `crates/os-analyze/src/tabs/ai_search.rs`, `ai_search/{access,llms_txt,robots}.rs`, `issues/mod.rs`, `analysis/trigger.rs` | Schnittstellen (Katalog, gespeichertes Ergebnis) |
| `crates/os-app/src/commands/{ai_search,ai_preview,sidebar,export,analysis}.rs`, `session/analysis.rs`, `dto/*` | Command-Namen und Antwortformen |
| `crates/os-export/src/reports/prereq.rs`, `catalog/{reports,reports_ai_search,bulk_issues}.rs`, `reports/mod.rs` | Report-Namen, Verfügbarkeit |
| `crates/os-cli/src/{lib,args,exec,signals,registry}.rs`, `crates/os-cli/tests/common/mod.rs`, `cli_load.rs`, `acceptance_f02_ai_switch.rs` | CLI-Aufruf, Testhilfen |
| `crates/os-testsite/src/lib.rs`, `crates/os-store/src/paths.rs`, Manifeste von os-app/os-cli/os-export | Fixture-Format, Pfade, Abhängigkeiten |
| `core/issues/catalog.d/ai_search.toml`, `core/issues/texts/{de,en}.d/ai_search.toml`, `docs/issues/ai-search-invalid-llms-txt.md` | nur angesehen (Lieferung), nicht als Erwartung |
