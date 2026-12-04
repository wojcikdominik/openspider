# Changelog

## [Unreleased]

- Frühe Beta für SEO-Agenturen in Vorbereitung. Plattform-Smoke, Archiv-Kompatibilität und noch offene M2-Parität bleiben vor der Freigabe zu prüfen.

## [1.1.0] - 2026-12-07

OpenSpider 1.1 brings the AI core: you connect your own AI provider account, decide which data may be sent, and let AI questions classify the pages of a crawl. Nothing is sent to an AI provider until you have connected an account and given your consent. Crawling, analysis and exports otherwise work as in 1.0.4.

- AI switch: Settings → General → "AI" shows or hides all AI features. It is on by default, also after the update from 1.0.x, and you can switch it off at any time. When it is off, nothing of the AI is visible, neither in the app nor in exports, on the command line or via MCP, and OpenSpider sends no AI request. Results of earlier AI runs stay unchanged in the crawl file.
- AI accounts: under Settings → AI → Accounts you store a key for Anthropic, OpenAI or OpenRouter and test it with "Connect"; for Ollama you enter the address of your local server instead. On macOS and Windows the key is kept in the system keychain and is never shown again; only its last four characters are visible. The same accounts appear in Configuration → API Access under "AI".
- Consent before the first request: before data goes to a provider for the first time, the dialog "Confirm data flow" lists provider, model, host and the fields that are sent. Consent applies per provider, task and set of fields; if a field is added, OpenSpider asks again. Settings → AI → AI data flow shows the overview at any time, exports it as CSV and revokes consent per provider. E-mail addresses, phone numbers and IBANs are replaced before sending; this redaction is on by default.
- Cost and budget: every crawl has a hard budget for paid APIs (default 5.00 USD), with optional sub-budgets for all AI tasks and per task type and a warning threshold, under Configuration → Spider → AI. If the expected cost reaches the confirmation threshold (default 1.00 USD) or is above half of the remaining budget, the dialog "Cost estimate" appears, and no request is sent without "Start". The status bar shows the cost so far as "Cost". Under Settings → AI → Accounts → "Prices …" you can enter your own price per model; it takes precedence over the built-in price table.
- AI questions: Configuration → Spider → AI → "Open question library …" lists five system questions (page type, search intent, soft 404, title matches content, meta description matches content). You activate the ones you need; none is active by default. You can write your own questions as JSON with a check while you type, copy a system question, import and export question files and compare versions.
- AI analysis: the new tab "AI Decisions" (in the navigation under "Custom") has "Start AI analysis" for a finished or paused crawl. With "Run AI questions automatically during the crawl" (on by default) active questions run while the crawl is running. "Stop" ends a run, "Raise budget and continue …" sends only the entries stopped by the budget again, and the context menu of the table offers "AI → Retry failed requests", "AI → Retry refusals" and a retry with another model.
- Results: every active question adds its columns to the tab; thresholds next to the table change columns and filters at once, without new requests. The detail tab "AI Decisions" shows the full distribution of an answer for the selected URL. Answers can be exported with the tab and, in long format, as "All Answers".
- Title and meta description suggestions: "Generate suggestions…" in the new tab "AI Suggestions", or "AI → Generate suggestions for selected URLs…" in the context menu of the tabs "Page Titles", "Meta Description" and "AI Suggestions", opens a dialog for the elements, the scope (default issue filters, selected URLs, a segment or all indexable URLs) and an optional CSV file with focus terms. Consent for exactly these elements and the cost estimate follow. OpenSpider checks every candidate for length, pixel width, duplicates, format and page language and shows a SERP preview. You accept, edit or reject candidates, also candidate 1 for several URLs at once, and export the accepted values with "Accepted Suggestions". Suggestions can be generated after the crawl or while it is paused.
- Model choice: under Configuration → Spider → AI → "Model choice per task" you choose a model, the reasoning level, the output limit and a fallback list for each task type.
- AI Log and cache: View → AI Log lists every request with tokens, cost and status, with totals and filters by task, model, status and period. "Export …" writes the complete "Request Log". Results are cached in the crawl file; in the same view you clear the cache of a task or question or import the AI cache of another crawl file.
- AI Search: the tab "AI Search" evaluates the robots.txt that the crawl has already loaded for the tokens of known AI crawlers, without additional requests, and does so again with every crawl analysis. "Check llms.txt" fetches /llms.txt and /llms-full.txt once per internal host and reports errors, broken links and links to non-indexable pages. The report "AI Crawler Access" exports the access table.
- Command line, MCP, Linux and Docker: the CLI and the MCP server follow the same switch. AI keys can also come from the environment variables `OPENSPIDER_AI_KEY_ANTHROPIC`, `OPENSPIDER_AI_KEY_OPENAI` and `OPENSPIDER_AI_KEY_OPENROUTER`; on Linux and in Docker this is the only way. The MCP server offers the same 17 tools as in 1.0.4 and includes the AI tabs and columns in its answers while the switch is on; a running server follows the switch with every call. Suggestions are only available in the app, not on the command line or via MCP.

This version also fixes the following errors:

- Settings could be lost: a change in the settings window that was waiting for an earlier change of the same window to be saved was lost if the window was closed or reloaded or OpenSpider was quit before. This error existed since 1.0.0. Waiting changes are now sent when the window closes; closing the settings window and quitting wait at most 3 seconds for them to be saved.
- "database is locked" with segments: assigning segments could fail with "database is locked" while another step wrote to the crawl file at the same time, for example the crawl analysis. The assignment now waits for the crawl file. It always uses the segment rules stored at that moment, and the segment counts in the sidebar come from one consistent state. On the command line, `--load-crawl` also assigns segments with the stored rules.
- Faster segment statistics: the segment statistics in the sidebar are now calculated noticeably faster.
- Table refresh during a crawl: a table whose search could not finish in time while a crawl was running retried without a pause and filled the log. It now waits at least 2 seconds between attempts and stops when no further changes arrive.
- Keyboard: a key event without a key name, as sent by autofill on Windows, no longer causes an error.
- Security: the library that reads spreadsheet files for list mode (.xls, .xlsb, .ods) is updated to a version that fixes crashes and unbounded memory use with malformed files (RUSTSEC-2026-0628).

Known limitations:

- Linux and Docker without the app: consent cannot be given there in this version, so AI questions produce no results.

### Deutsch

OpenSpider 1.1 bringt den KI-Kern: Sie verbinden Ihr eigenes Konto bei einem KI-Anbieter, legen fest, welche Daten gesendet werden dürfen, und lassen die Seiten eines Crawls mit KI-Fragen einordnen. An einen KI-Anbieter geht nichts, bevor Sie ein Konto verbunden und eingewilligt haben. Crawlen, Analyse und Exporte arbeiten sonst wie in 1.0.4.

- Schalter „KI“: Einstellungen → Allgemein → „KI“ blendet alle KI-Funktionen ein oder aus. Er ist standardmäßig an, auch nach dem Update von 1.0.x, und lässt sich jederzeit ausschalten. Ist er aus, ist nichts von der KI sichtbar, weder in der App noch in Exporten, auf der Kommandozeile oder über MCP, und OpenSpider sendet keine KI-Anfrage. Ergebnisse früherer KI-Läufe bleiben in der Crawl-Datei unverändert.
- KI-Konten: Unter Einstellungen → KI → Konten hinterlegen Sie einen Schlüssel für Anthropic, OpenAI oder OpenRouter und prüfen ihn mit „Verbinden“; für Ollama geben Sie stattdessen die Adresse Ihres lokalen Servers an. Unter macOS und Windows liegt der Schlüssel im Schlüsselbund des Systems und wird nie wieder angezeigt; sichtbar sind nur die letzten vier Zeichen. Dieselben Konten stehen unter Konfiguration → API-Zugriff im Abschnitt „KI“.
- Einwilligung vor der ersten Anfrage: Bevor zum ersten Mal Daten an einen Anbieter gehen, nennt der Dialog „Datenfluss bestätigen“ Anbieter, Modell, Host und die gesendeten Felder. Die Einwilligung gilt je Anbieter, Aufgabe und Feldmenge; kommt ein Feld hinzu, fragt OpenSpider erneut. Einstellungen → KI → KI-Datenfluss zeigt die Übersicht jederzeit, exportiert sie als CSV und widerruft die Einwilligung je Anbieter. E-Mail-Adressen, Telefonnummern und IBANs werden vor dem Senden ersetzt; diese Schwärzung ist standardmäßig an.
- Kosten und Budget: Jeder Crawl hat ein festes Budget für bezahlte APIs (Standard 5,00 USD), dazu wahlweise Teilbudgets für alle KI-Aufgaben und je Aufgabentyp sowie eine Warnschwelle, unter Konfiguration → Spider → KI. Erreichen die erwarteten Kosten die Bestätigungsschwelle (Standard 1,00 USD) oder liegen sie über der Hälfte des Restbudgets, erscheint der Dialog „Kostenvoranschlag“, und ohne „Starten“ wird keine Anfrage gesendet. Die Statusleiste zeigt die bisherigen Kosten im Feld „Kosten“. Unter Einstellungen → KI → Konten → „Preise …“ tragen Sie eigene Preise je Modell ein; sie haben Vorrang vor der mitgelieferten Preistabelle.
- KI-Fragen: Konfiguration → Spider → KI → „Fragenbibliothek öffnen …“ zeigt fünf Systemfragen (Seitentyp, Suchintention, Soft 404, Title passt zum Inhalt, Meta Description passt zum Inhalt). Sie aktivieren die Fragen, die Sie brauchen; standardmäßig ist keine aktiv. Eigene Fragen schreiben Sie als JSON mit Prüfung während der Eingabe, kopieren eine Systemfrage, importieren und exportieren Fragendateien und vergleichen Versionen.
- KI-Analyse: Der neue Tab „KI-Entscheidungen“ (in der Navigation unter „Benutzerdefiniert“) bietet für einen beendeten oder pausierten Crawl „KI-Analyse starten“. Mit „KI-Fragen automatisch während des Crawls ausführen“ (standardmäßig an) laufen aktive Fragen schon während des Crawls. „Stoppen“ beendet einen Lauf, „Budget erhöhen und fortsetzen …“ sendet nur die durch das Budget gestoppten Einträge erneut, und das Kontextmenü der Tabelle bietet „KI → Fehlgeschlagene erneut anfragen“, „KI → Refusals erneut versuchen“ und einen neuen Versuch mit einem anderen Modell.
- Ergebnisse: Jede aktive Frage ergänzt den Tab um ihre Spalten; Schwellwerte neben der Tabelle ändern Spalten und Filter sofort, ohne neue Anfragen. Der Detail-Tab „KI-Entscheidungen“ zeigt für die gewählte URL die vollständige Verteilung einer Antwort. Antworten lassen sich mit dem Tab und im Langformat als „Alle Antworten“ exportieren.
- Title- und Meta-Vorschläge: „Vorschläge erzeugen…“ im neuen Tab „KI-Vorschläge“ oder „KI → Vorschläge für markierte URLs erzeugen…“ im Kontextmenü der Tabs „Seitentitel“, „Meta-Beschreibung“ und „KI-Vorschläge“ öffnet einen Dialog für die Elemente, den Geltungsbereich (Standard nach Problemfiltern, markierte URLs, ein Segment oder alle indexierbaren URLs) und eine optionale CSV-Datei mit Fokus-Begriffen. Danach folgen die Einwilligung für genau diese Elemente und der Kostenvoranschlag. OpenSpider prüft jeden Kandidaten auf Länge, Pixelbreite, Dubletten, Format und Seitensprache und zeigt eine SERP-Vorschau. Sie übernehmen, bearbeiten oder verwerfen Kandidaten, auch Kandidat 1 für mehrere URLs auf einmal, und exportieren die übernommenen Werte mit „Accepted Suggestions“. Vorschläge lassen sich nach dem Crawl oder in der Pause erzeugen.
- Modellwahl: Unter Konfiguration → Spider → KI → „Modellwahl je Aufgabe“ wählen Sie je Aufgabentyp Modell, Reasoning-Stufe, Ausgabegrenze und eine Ersatzliste.
- KI-Protokoll und Cache: Ansicht → KI-Protokoll listet jede Anfrage mit Tokens, Kosten und Status, mit Summen und Filtern nach Aufgabe, Modell, Status und Zeitraum. „Exportieren …“ schreibt das vollständige „Anfrageprotokoll“. Ergebnisse werden in der Crawl-Datei zwischengespeichert; in derselben Ansicht leeren Sie den Cache einer Aufgabe oder Frage oder übernehmen den KI-Cache einer anderen Crawl-Datei.
- KI-Suche: Der Tab „KI-Suche“ wertet die vom Crawl bereits geladene robots.txt für die Tokens bekannter KI-Crawler aus, ohne zusätzliche Anfragen, und wiederholt das bei jeder Crawl-Analyse. „llms.txt prüfen“ ruft /llms.txt und /llms-full.txt je internem Host einmal ab und meldet Fehler, defekte Links und Links auf nicht indexierbare Seiten. Der Bericht „Zugriff der KI-Crawler“ exportiert die Zugriffstabelle.
- Kommandozeile, MCP, Linux und Docker: CLI und MCP-Server folgen demselben Schalter. KI-Schlüssel können auch aus den Umgebungsvariablen `OPENSPIDER_AI_KEY_ANTHROPIC`, `OPENSPIDER_AI_KEY_OPENAI` und `OPENSPIDER_AI_KEY_OPENROUTER` kommen; unter Linux und in Docker ist das der einzige Weg. Der MCP-Server bietet dieselben 17 Werkzeuge wie 1.0.4 und nimmt die KI-Tabs und -Spalten in seine Antworten auf, solange der Schalter an ist; ein laufender Server folgt dem Schalter bei jedem Aufruf. Vorschläge gibt es nur in der App, nicht auf der Kommandozeile und nicht über MCP.

Außerdem behebt diese Version folgende Fehler:

- Einstellungen gingen verloren: Eine Änderung im Einstellungsfenster, die darauf wartete, dass eine frühere Änderung desselben Fensters gespeichert war, ging verloren, wenn das Fenster vorher geschlossen oder neu geladen oder OpenSpider beendet wurde. Den Fehler gab es seit 1.0.0. Wartende Änderungen werden jetzt beim Schließen gesendet; das Schließen des Einstellungsfensters und das Beenden warten höchstens 3 Sekunden, bis sie gespeichert sind.
- „database is locked“ bei Segmenten: Die Segmentzuordnung konnte mit „database is locked“ scheitern, während ein anderer Schritt gleichzeitig in die Crawl-Datei schrieb, zum Beispiel die Crawl-Analyse. Die Zuordnung wartet jetzt auf die Crawl-Datei. Sie verwendet immer die in diesem Moment gespeicherten Segmentregeln, und die Segmentzahlen in der Seitenleiste stammen aus einem einheitlichen Stand. Auf der Kommandozeile ordnet auch `--load-crawl` die Segmente mit den gespeicherten Regeln zu.
- Schnellere Segment-Statistik: Die Segment-Statistik in der Seitenleiste wird jetzt spürbar schneller berechnet.
- Aktualisierung von Tabellen während eines Crawls: Eine Tabelle, deren Suche bei laufendem Crawl nicht rechtzeitig fertig wurde, versuchte es ohne Pause erneut und füllte das Protokoll. Sie wartet jetzt mindestens 2 Sekunden zwischen den Versuchen und hört auf, wenn keine Änderungen mehr eintreffen.
- Tastatur: Ein Tastaturereignis ohne Tastenangabe, wie es die automatische Vervollständigung unter Windows sendet, löst keinen Fehler mehr aus.
- Sicherheit: Die Bibliothek, die Tabellendateien für den Listenmodus liest (.xls, .xlsb, .ods), ist auf eine Version angehoben, die Abstürze und unbegrenzten Speicherverbrauch bei fehlerhaften Dateien behebt (RUSTSEC-2026-0628).

Bekannte Einschränkungen:

- Linux und Docker ohne App: Dort lässt sich in dieser Version keine Einwilligung erteilen; KI-Fragen bleiben deshalb ohne Ergebnis.

## [1.0.0-beta.2] - 2026-11-03

Wartungsversion ohne neue Funktionen: Sie prüft die automatische Aktualisierung von beta.1 auf eine neuere Version.

- App-Funktionen unverändert gegenüber beta.1.
- Bekannt: Der Chrome-Download auf Klick für JavaScript-Rendering folgt mit beta.3 (statt wie angekündigt mit beta.2).

## [1.0.0-beta.1] - 2026-11-03

Erste offene Beta. Rückmeldungen bitte über Hilfe → „Feedback geben…“ oder https://openspider.de/beta/.

- Desktop-App für macOS (Apple Silicon und Intel, signiert und notarisiert) und Windows x64 (signiert über Azure Artifact Signing).
- Automatische Update-Prüfung (abschaltbar) mit Download im Hintergrund; Installation sofort oder beim Beenden, nie während eines laufenden Crawls.
- Live-Crawl flüssiger: gemeinsame, gedrosselte Zählung für Übersicht, Probleme und Filter; Übersicht zeichnet nur geänderte Zeilen neu.
- „Top-Probleme“ und „Befunde“ laden nach Crawl-Ende schnell; Pause, Fortsetzen und Beenden halten die Crawl-Datei sauber.
- Alte Crawls und Einstellungen werden beim Öffnen übernommen.
- Bekannt: JavaScript-Rendering nutzt in dieser Beta ein installiertes Chrome; der Download auf Klick folgt mit beta.2.

## [1.0.0-beta.0] - 2026-10-30

- Technischer Trockenlauf der Release-Orchestrierung: Desktop-Installer, CLI-Archive, Update-Manifeste und SHA-256-Prüfsummen.
- Dieser Stand dient der Prüfung des Release-Prozesses. Kein freigegebener Produktionsstand.
