# M4-S02 – Unabhängige Abnahmetests (Bericht)

- **Paket:** M4-S02 (1.1-Etappe): AI-123 (llms.txt / llms-full.txt), AI-121 mit Nachträgen 25.11. und 28.11.2026 (ohne
  Internal-Spalten), [M4]-Kriterien von UI-064 (Kategorie „AI Search“, 1.1-Anteil AI-123) und OUT-194, dazu AI-120
  (Katalog) und CRAWL-098/CRAWL-100, soweit AI-121 sie verlangt.
- **Zweig:** `ai/s02-tests` ab Bau-Stand `7b604231` (`ai/s02`).
- **Vorgehen:** Erwartungen nur aus `docs/spec/08-ai.md`, `01-crawl.md`, `05-ui.md`, `06-output-ops.md`. Bauer-Bericht,
  Bauer-Tests, Bauer-Commit-Texte und die Fixture `tests/fixtures/ai/search-llms/**` nicht als Quelle benutzt. Code nur
  gelesen für Aufruf und Ergebnisform (`ai.searchRun`, `export.report`/`export.catalog`, `catalog.filterCounts`,
  `sidebar.issues`, `os_analyze::ai_search::llms_txt::{check_llms, check_full}`, `os_analyze::issues::entry_for`).
- **Eigene Fixtures:** `tests/fixtures/ai/s02-acceptance/` – `site40` (40 interne HTML-URLs, 10 unter `/intern/`, Bild
  unter `/intern/`, externer Link), `rules` (7 HTML-URLs für CRAWL-098-Regeln), `small` (3 URLs), `robots/*.txt`,
  `llms/*.txt` (je Befundcode ein Fall mit genau einem Mangel), `llms-site/` (virtuelle Hosts `l-valid`, `l-links`,
  `l-html`, `l-404`, `l-big` (60 MiB `llms-full.txt` per `body_size`), `l-robots`, `l-invalid`). Der BOM/CRLF-Fall steht
  im Testcode, weil `.gitattributes` (`* text=auto eol=lf`) CRLF in Fixture-Dateien normalisieren würde.

## Testzahlen (Endstand Lauf 3; fmt und Clippy grün)

| Crate / Testziel | grün | rot |
|---|---|---|
| os-analyze `acceptance_s02_llms_format` | 12 | 1 |
| os-app `acceptance_s02_access` | 14 | 1 |
| os-app `acceptance_s02_llms` | 8 | 4 |
| **gesamt** | **34** | **6** |

## Kriterium → Test → Ergebnis

| Spec-Kriterium | Test (Datei › Funktion) | Ergebnis |
|---|---|---|
| AI-121 K1: GPTBot `Blocked` (`Matched Group = GPTBot`), OAI-SearchBot `Allowed` (`*`); `Matched Rule` der Startseite | access › `gptbot_blocked_by_own_group_oai_searchbot_allowed_by_star` | grün |
| AI-121 K2: ClaudeBot `/intern/` 10 von 40 → `Partially Blocked`, `25.00`; Nachtrag 25.11.: Bild unter `/intern/` und externer Link zählen nicht | access › `claudebot_partially_blocked_25_percent_images_and_external_not_counted` | grün |
| AI-121 Nachtrag 25.11.: Startseite gesperrt/39 erlaubt, Startseite erlaubt/39 gesperrt → `Partially Blocked`; alle 40 → `Blocked` | access › `access_value_follows_homepage_and_base_set` | grün |
| AI-121 Nachtrag 25.11.: ohne gecrawlte HTML-URL, Startseite gesperrt → `Blocked` | access › `host_without_crawled_html_and_blocked_homepage_is_blocked` | grün |
| AI-121 K3: ohne robots.txt (404) → alle `No robots.txt` | access › `host_without_robots_txt_is_no_robots_txt_for_all_tokens` | grün |
| AI-121 K3 + Nachtrag 25.11.: 5xx, „Host als gesperrt behandeln“ → `robots.txt Error`, Startseite gesperrt, `100.00` | access › `robots_5xx_with_block_host_policy_is_error_and_fully_blocked` | **rot – Befund B-1** (gegen die Lieferung) |
| AI-121 Nachtrag 25.11.: 5xx, „Alles erlauben“ → `robots.txt Error`, Startseite erlaubt, `0.00` | access › `robots_5xx_with_allow_all_policy_is_error_and_nothing_blocked` | grün |
| AI-121 K4 / CRAWL-098: Token case-insensitiv, gleichnamige Gruppen zusammengeführt, Gruppengrenze über `Sitemap:`, längste Regel, Gleichstand → Allow, `*`/`$`, Query, leeres `Disallow:`, `*` nur ohne spezifische Gruppe | access › `crawl_098_group_and_precedence_rules_apply_to_ai_tokens` | grün |
| AI-121 K4 / CRAWL-098: BOM, CRLF, Kommentare, Leerzeichen vor `:`; `Matched Group = none`; `33.33` | access › `bom_crlf_comments_and_no_matching_group` | grün |
| AI-121 K5: Kontroll-Tokens wie Crawler ausgewertet, Spalte `Note` | access › `control_tokens_are_evaluated_and_carry_a_note` | grün |
| AI-121 K6: keine zusätzlichen HTTP-Requests (Request-Log unverändert) | access › `evaluation_sends_no_http_request` | grün |
| AI-121 Eingaben / AI-120: Standard = alle nicht veralteten Tokens (25 der Mindestliste, ohne `anthropic-ai`, `Google-NotebookLM`), Kategorie und Betreiber | access › `default_selection_is_all_non_deprecated_catalog_tokens` | grün |
| AI-121 Eingaben (Nachtrag 28.11.): eigene Auswahl, auch veraltetes Token | access › `own_token_selection_limits_the_report` | grün |
| OUT-194 [M4] / AI-121 Ausgabe: Report im Exportkatalog, CSV mit Spalten und Werten | access › `report_export_has_columns_and_values` | grün |
| Schalter „KI (Vorschau)“ (E-2 b, OUT-201-Festlegung): ohne Schalter keine Auswertung, Report nicht gelistet | access › `switch_off_hides_evaluation_and_report` | grün |
| AI-123 K1: gültige Datei → `Valid`, `Sections = 3`, `Links = 6` (Format) | format › `valid_file_has_three_sections_and_six_links` | grün |
| AI-123 K1 (App): dasselbe über `ai.searchRun`, dazu Status, Content Type, Size, Encoding, External Links; llms-full.txt geprüft | llms › `valid_llms_txt_counts_sections_and_links` | grün |
| AI-123 K2: `missing_h1`, `multiple_h1`, `h1_not_first`, `heading_level`, `invalid_link_item`, `empty_section`, `not_utf8`, `html_instead_of_markdown` je Fixture-Fall mit Zeile | format › je ein Test (8 Funktionen, dazu `<!DOCTYPE` groß) | grün |
| AI-123 Ausgabe „Detailansicht mit Zeilennummern“ (App) | llms › `findings_carry_line_numbers` | grün |
| AI-123 K3: Soft-404 → `html_instead_of_markdown`, `Valid = false`; Filter `Invalid llms.txt`; Issue `Invalid llms.txt` (Warning, Low) | llms › `soft_404_html_is_invalid_not_missing` | **rot bis S02b** (B-2, K4-77) |
| AI-123 K3: 404 → Filter `Missing llms.txt`, nicht `Invalid`; kein Issue | llms › `missing_llms_txt_is_filter_only` | **rot bis S02b** (B-2, K4-77) |
| AI-123 K4: 404-Link → `Broken Links` und Issue; `noindex` → `Non-Indexable Links`; Filter | llms › `broken_and_non_indexable_links_reach_columns_filters_and_issue` | **rot bis S02b** (B-2, K4-77; Spaltenwerte grün) |
| AI-123 „verlinkte URLs crawlen“ aus: kein Abruf, Abgleich nur mit Crawl-Daten | llms › `crawl_links_off_fetches_no_linked_url` | grün |
| AI-123 K5: relative Links gegen die Datei-URL | llms › `relative_links_are_resolved_against_the_file_url` | grün |
| AI-123 K6: `llms-full.txt` > 10 MB → `large_file`; gelesen ≤ 50 MB; Schwelle einstellbar | llms › `large_llms_full_txt_warns_and_is_read_up_to_50_mb`, format › `llms_full_size_warning` | grün |
| AI-123 Beschreibung: einmal je Host, Crawl-User-Agent; interne verlinkte URL abgerufen, externe nicht | llms › `files_fetched_once_per_host_with_crawl_user_agent` | grün |
| AI-123 Beschreibung: robots.txt-Modus „Respektieren“ | llms › `robots_txt_mode_respect_prevents_fetch` | grün |
| AI-123 llms-full.txt: Kodierung | format › `llms_full_encoding` | grün |
| AI-123 Ausgabe: vier Filter im Tab „AI Search“ erreichbar | llms › `llms_filters_are_listed_in_the_ai_search_tab` | **rot bis S02b** (B-2, K4-77) |
| UI-064 [M4]: `Invalid llms.txt` (Warning, Low, T-W2/P-L1), `llms.txt With Broken Links` (Issue, Low, T-I1/P-L2) im Katalog; `Missing llms.txt` kein Issue | format › `ai_search_llms_issues_are_in_the_catalog` | **rot bis S02b** (B-3, K4-76) |
| UI-064 [M4]: ohne Prüfung keine AI-Search-Issues; ohne Schalter keine Prüfung, kein Abruf | llms › `no_issues_without_check_and_no_check_without_switch` | grün |

## Einordnung der roten Tests

| Test | Spec-ID | Erwartung aus | Einordnung |
|---|---|---|---|
| access › `robots_5xx_with_block_host_policy_is_error_and_fully_blocked` | AI-121, CRAWL-100 | 08 AI-121, Nachtrag 25.11.2026, Kriterium „`ai-5xx.test` mit beiden Einstellungen … `100.00` bei „Host als gesperrt behandeln““ | **Befund B-1 gegen die Lieferung** (nicht Teil von S02b) |
| format › `ai_search_llms_issues_are_in_the_catalog` | UI-064 [M4], AI-123 | 05 UI-064 Liste „AI Search“ [M4] und Kriterium [M4]; 08 AI-123 „Ausgabe“ (Issues mit Typ/Priorität/Codes) | rot bis S02b (K4-76) |
| llms › `soft_404_html_is_invalid_not_missing` | AI-123, UI-064 [M4] | 08 AI-123 Kriterium 3 und „Ausgabe“ (Filter, Issue `Invalid llms.txt`) | rot bis S02b (K4-77, K4-76); Prüfwerte selbst grün |
| llms › `missing_llms_txt_is_filter_only` | AI-123, UI-064 [M4] | 08 AI-123 Kriterium 3 („im Filter `Missing llms.txt`“) | rot bis S02b (K4-77) |
| llms › `broken_and_non_indexable_links_reach_columns_filters_and_issue` | AI-123, UI-064 [M4] | 08 AI-123 Kriterium 4 („im Issue“) und „Ausgabe“ (Filter) | rot bis S02b (K4-77, K4-76); Spaltenwerte grün |
| llms › `llms_filters_are_listed_in_the_ai_search_tab` | AI-123, UI-064 [M4] | 08 AI-123 „Ausgabe“ (vier Filter im Tab „AI Search“) | rot bis S02b (K4-77) |

Kein roter Test ist ein Testfehler: der einzige Testfehler (Form der Filterzähler, Lauf 2) ist behoben; die Ursache
der fünf S02b-Fälle ist im Code bestätigt (Tab-Vorlage mit Platzhalterfiltern, leere Katalogdatei).

## Befunde

- **B-1 (mittel, Befund gegen die Lieferung, nicht S02b) – `Blocked %` bei 5xx und „Host als gesperrt behandeln“.** Spec: AI-121, Nachtrag 25.11.2026, Kriterium
  „`ai-5xx.test` mit beiden Einstellungen … `100.00` bei „Host als gesperrt behandeln““. Beobachtet (Host `s2-5xx.test`,
  robots.txt 503, nichts gecrawlt): `access = robots.txt Error`, `homepageAllowed = false` (richtig), aber
  `blockedPct = "0.00"`, `blockedUrls = 0`, `totalUrls = 0` für alle Tokens. Erwartet: `Blocked % = 100.00`. Ursache
  vermutlich: bei leerer Grundmenge (bei dieser Policy crawlt der Crawl den Host nicht) wird 0 / 0 als `0.00` ausgegeben.
- **B-2 (hoch, rot bis S02b, K4-77) – Filter des Tabs „AI Search“ nicht erreichbar.** Spec: AI-123 „Ausgabe“ (Filter `Missing llms.txt`,
  `Invalid llms.txt`, `llms.txt With Broken Links`, `llms.txt Links To Non-Indexable`), daraus abgeleitet die Issues
  (UI-064 [M4]). Beobachtet: `catalog.filterCounts` führt keinen der vier Filter, auch nicht nach `ai.searchRun`. Der
  Tab ist noch eine Vorlage aus M4-S01 (`crates/os-analyze/src/tabs/ai_search.rs`, Filter als Platzhalter mit Prädikat
  `0`; Platzhalter werden beim Zählen ausgelassen). Die Ergebniswerte der Prüfung selbst (Spalten, Befunde, Marken an der
  Host-Zeile) sind richtig. Folge: vier rote Tests; keine Treffer, keine Issues im Issues-Tab.
- **B-3 (hoch, rot bis S02b, K4-76) – Issues der Kategorie „AI Search“ fehlen im Katalog.** Spec: UI-064 [M4] (Liste „AI Search“) und AI-123
  „Ausgabe“: `Invalid llms.txt` (Warning, Low, `T-W2`/`P-L1`), `llms.txt With Broken Links` (Issue, Low, `T-I1`/`P-L2`).
  Beobachtet: `core/issues/catalog.d/ai_search.toml` enthält nur den Stub-Kopf; `issues::entry_for("AI Search",
  "Invalid llms.txt")` liefert `None`. Damit erscheint auch das Issue im Issues-Tab nicht (B-2).

## Spec-Unklarheiten

1. **Report-Name.** AI-121 nennt den Report „AI Crawler Access“; OUT-194 [M4] registriert nur `AI:AI Crawler
   Accessibility` (AI-125) und `AI:AI Search Readiness`, nicht diesen Report. Gebaut ist `AI:AI Crawler Access`. Die
   Tests nehmen `AI Crawler Access` oder `<Bereich>:AI Crawler Access` an. Bitte in OUT-194 nachtragen.
2. **Zeile bei `missing_h1`, `not_utf8`, `h1_not_first`.** „Befundcodes mit Zeilennummer“ legt nicht fest, welche Zeile
   eine fehlende H1 oder eine falsche Kodierung trägt und ob `h1_not_first` an der vorangehenden Überschrift oder an der
   H1 steht. Die Tests prüfen dort nur den Code (bzw. eine der beiden Zeilen).
3. **`<!doctype` in Großschreibung.** Die Spec schreibt `<!doctype`/`<html` klein; Soft-404-Seiten beginnen meist mit
   `<!DOCTYPE html>`. Getestet ist auch die Großschreibung (grün); eine Klarstellung „ohne Beachtung der
   Groß-/Kleinschreibung“ wäre sinnvoll.
4. **Zeilen der llms.txt-Filter.** Die Prüfung ist je Host; welche Tabellenzeilen ein Filter wie `Missing llms.txt`
   zeigt (Startseite? alle URLs des Hosts?), sagt die Spec nicht. Die Tests verlangen nur ≥ 1 Treffer bzw. 0.
5. **`Blocked %` bei leerer Grundmenge im Normalfall** (robots.txt erreichbar, Host vollständig gesperrt, nichts
   gecrawlt): nur für den 5xx-Fall festgelegt (`100.00`). Nicht geprüft.
6. **Schreibweise von `Matched Group`**, wenn die robots.txt das Token anders schreibt (`user-agent: gptbot`): `<token>`
   in Katalog- oder Dateischreibweise? Test vergleicht ohne Groß-/Kleinschreibung.
7. **MB** (10⁶ oder 2²⁰) bei 10 MB/50 MB. Tests mit deutlichem Abstand (11 MiB / 9·10⁶ B; 60 MiB, gelesen ≤ 50 MiB).
8. **`Size` bei abgeschnittenem Lesen** (Datei 60 MiB, gelesen ≤ 50 MiB): Dateigröße laut Header oder gelesene Bytes?
   Nicht geprüft.
9. **„Datei-URL“ nach Weiterleitung** der llms.txt (Auflösung gegen angefragte oder letzte URL): nicht geprüft.

## Nicht geprüft

- Internal-Spalten `AI Search Bots Blocked`, `AI Training Bots Blocked`, `AI User Fetchers Blocked` und die Sperren je
  URL: späteres Paket (Auftrag).
- Rate-Limit beim llms.txt-Abruf: von außen nicht deterministisch messbar ohne Zeitsteuerung; nicht geprüft.
- Oberfläche (Tab „AI Search“ › Bereich „llms.txt“, Detailansicht, Auswahl der Tokens in der App): kein Playwright laut
  Auftrag; geprüft ist das Ergebnis des IPC-Commands, das die Oberfläche anzeigt.
- CLI `--save-report` für den Report: in 1.1 gibt es keinen KI-Lauf in der CLI (AI-022 erst 1.2); nicht geprüft.
- Mehrere interne Hosts in einem Crawl: je Test ein Host.
- Weiterleitungen der llms.txt, `llms-full.txt`-Markdown-Grundstruktur über das Kodierungs-/Größen-Kriterium hinaus.

## Läufe (Mac mini, unter `heavy.lock`, Bau-Baum `wt/ai-s02`)

| Lauf | Log | Ergebnis |
|---|---|---|
| 1 | `/Volumes/osbuild/openspider/ai-s02-tests-run1.log` | format 12/1, access 14/1; `acceptance_s02_llms` nicht gelaufen (ohne `--no-fail-fast`) |
| 2 | `/Volumes/osbuild/openspider/ai-s02-tests-run2.log` | wie Endstand, aber Testfehler im eigenen Hilfsmittel (Filterzähler-Form) und ein Clippy-Fund im eigenen Test |
| 3 | `/Volumes/osbuild/openspider/ai-s02-tests-run3.log` | Endstand: 34 grün, 6 rot; `cargo fmt --all --check` grün; `cargo clippy -p os-app -p os-analyze --all-targets --locked -- -D warnings` grün |

Zwischen Lauf 2 und 3 korrigiert: Hilfsfunktion `filter_count` las `filter` als Text statt `filter.id`/`filter.count`
(Antwortform `{tab, filter: {id, count, …}}`). Die vier roten llms-Tests blieben danach rot; Ursache ist B-2 (Filter als
Platzhalter beim Zählen ausgelassen), im Code bestätigt.
