# Changelog

## [Unreleased]

- Frühe Beta für SEO-Agenturen in Vorbereitung. Plattform-Smoke, Archiv-Kompatibilität und noch offene M2-Parität bleiben vor der Freigabe zu prüfen.

## [1.1.1] - 2026-12-10

OpenSpider 1.1.1 fixes three things reported right after 1.1.0: the page type of homepages, the message after an export and the review panel of the AI suggestions. Crawling, analysis and exports otherwise work as in 1.1.0.

- AI Page Type: a homepage that mainly lists products, categories or posts was classified as "category". The question "AI Page Type" now treats the entry page of a website as "homepage", including the entry page of a language or country version such as "/en/". The question has version 1.1.0. Existing crawls keep their answers and show the note "Question updated (1.0.0 → 1.1.0) – analyse again?"; only "Analyse again" sends new requests.
- Message after an export: with a long file path, "Open folder" was cut off and the "Close" button lay outside the window. The path now wraps, and both buttons stay inside the message. This also applies to other messages of this kind.
- Message after an export closes itself: a message about a successful export without warnings disappears after 10 seconds. It stays as long as the pointer rests on it or the keyboard focus is in it. Messages about errors, cancelled exports, warnings or skipped exports stay until you close them.
- Review panel in the "AI Suggestions" tab: "Collapse" only hid the content, and the panel kept almost its full width. Collapsed, it is now a narrow strip with the "Expand" button, and the table gets the width. OpenSpider remembers the state after a restart. For selected URLs, "AI → Generate suggestions for selected URLs…" stays available in the context menu of the table.

### Deutsch

OpenSpider 1.1.1 behebt drei Punkte, die direkt nach 1.1.0 gemeldet wurden: den Seitentyp von Startseiten, die Meldung nach einem Export und den Prüfbereich der KI-Vorschläge. Crawlen, Analyse und Exporte arbeiten sonst wie in 1.1.0.

- AI Page Type: Eine Startseite, die vor allem Produkte, Kategorien oder Beiträge auflistet, wurde als „category“ eingeordnet. Die Frage „AI Page Type“ wertet die Einstiegsseite einer Website jetzt als „homepage“, auch die Einstiegsseite einer Sprach- oder Länderversion wie „/en/“. Die Frage hat Version 1.1.0. Vorhandene Crawls behalten ihre Antworten und zeigen den Hinweis „Frage aktualisiert (1.0.0 → 1.1.0) – neu analysieren?“; erst „Neu analysieren“ sendet neue Anfragen.
- Meldung nach einem Export: Bei einem langen Dateipfad war „Ordner öffnen“ abgeschnitten, und die Schaltfläche „Schließen“ lag außerhalb des Fensters. Der Pfad wird jetzt umbrochen, und beide Schaltflächen bleiben in der Meldung. Das gilt auch für andere Meldungen dieser Art.
- Meldung nach einem Export schließt sich selbst: Eine Meldung über einen erfolgreichen Export ohne Warnungen verschwindet nach 10 Sekunden. Sie bleibt stehen, solange der Mauszeiger auf ihr liegt oder der Tastaturfokus in ihr steht. Meldungen über Fehler, abgebrochene Exporte, Warnungen oder übersprungene Exporte bleiben, bis Sie sie schließen.
- Prüfbereich im Tab „KI-Vorschläge“: „Einklappen“ blendete nur den Inhalt aus, der Bereich blieb fast so breit wie vorher. Eingeklappt ist er jetzt ein schmaler Streifen mit der Schaltfläche „Ausklappen“, und die Tabelle erhält die Breite. OpenSpider merkt sich den Zustand über einen Neustart hinweg. Für markierte URLs bleibt „KI → Vorschläge für markierte URLs erzeugen…“ über das Kontextmenü der Tabelle erreichbar.

## [1.1.0] - 2026-12-09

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
- Security: the library that reads and writes JSON is updated to a version that fixes two reported vulnerabilities. According to the advisory, specially crafted JSON, for example in a crawled page, could crash a program that reads it (RUSTSEC-2026-0650). OpenSpider's own code does not use the function affected by the second one (RUSTSEC-2026-0649).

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
- Sicherheit: Die Bibliothek, die JSON liest und schreibt, ist auf eine Version angehoben, die zwei gemeldete Schwachstellen behebt. Laut Meldung konnte speziell präpariertes JSON, zum Beispiel in einer gecrawlten Seite, ein Programm beim Lesen zum Absturz bringen (RUSTSEC-2026-0650). Die von der zweiten Meldung betroffene Funktion verwendet OpenSpiders eigener Code nicht (RUSTSEC-2026-0649).

Bekannte Einschränkungen:

- Linux und Docker ohne App: Dort lässt sich in dieser Version keine Einwilligung erteilen; KI-Fragen bleiben deshalb ohne Ergebnis.

## [1.0.4] - 2026-11-30

OpenSpider 1.0.4 fixes errors in the display at the end of a crawl, in the saved choice of "Overview" and in the automatic crawl retention. Crawling, analysis and exports otherwise work as in 1.0.3.

- Overview at the end of a crawl: after a crawl ended, the Overview and Issues tabs in the sidebar could stay at an earlier count, and the final status such as "Completed" could appear before the final figures. The final status now appears once Overview and Issues show the final state, at most 3 seconds after the end of the crawl. If neither tab is open, nothing waits.
- Very short crawls and crawls from elsewhere: if a window sees a crawl for the first time when it has already ended, for example a very short crawl or one started in another window, via MCP or on the command line, the final status appears at once. Overview and Issues then load the final figures without any action and show no figures until then, never those of a previous crawl.
- No avoidable wait: OpenSpider now counts the final state, including the changes made by the automatic crawl analysis, before it reports the end of the crawl. The result of the automatic analysis appears in the status bar together with the final status, not before. After a quiet phase the status bar shows a change at once instead of a quarter of a second later; it still updates at most four times per second.
- "Overview" at crawl start: if you chose "Overview" in the navigation above the tabs shortly after OpenSpider had started, starting a crawl could switch back to the tabs. This happened mainly on macOS. The choice now stays.
- Saved interface settings: saving the window layout, for example after you resized the sidebar, could overwrite an interface setting saved at the same moment, such as the choice of "Overview". OpenSpider now keeps both.
- Crawl retention: after a change under Settings → Crawls, a pending cleanup could still delete by the setting that applied when it was triggered, for example after you had switched back to "Never delete automatically". Two quick changes in a row could also leave the earlier one in effect for the hourly cleanup. Each cleanup now reads the saved settings when it starts. With "Never delete automatically", the default, no cleanup runs in the background.
- Quitting during the crawl retention: if you quit OpenSpider while the automatic retention is running, OpenSpider now waits for the step in progress, at most 5 seconds, and skips steps that have not started yet.

### Deutsch

OpenSpider 1.0.4 behebt Fehler in der Anzeige am Ende eines Crawls, bei der gespeicherten Wahl „Übersicht“ und in der automatischen Crawl-Aufbewahrung. Crawlen, Analyse und Exporte arbeiten sonst wie in 1.0.3.

- Übersicht am Ende eines Crawls: Nach dem Ende eines Crawls konnten die Tabs „Übersicht“ und „Befunde“ in der Seitenleiste auf einem älteren Stand stehen bleiben, und der Endstatus wie „Fertig“ konnte vor den Endzahlen erscheinen. Der Endstatus erscheint jetzt, sobald „Übersicht“ und „Befunde“ den Endstand zeigen, längstens 3 Sekunden nach dem Ende des Crawls. Ist keiner der beiden Tabs geöffnet, wird nicht gewartet.
- Sehr kurze Crawls und Crawls von anderswo: Sieht ein Fenster einen Crawl zum ersten Mal, wenn er schon beendet ist, zum Beispiel einen sehr kurzen Crawl oder einen, der in einem anderen Fenster, über MCP oder auf der Kommandozeile gestartet wurde, erscheint der Endstatus sofort. „Übersicht“ und „Befunde“ laden die Endzahlen dann ohne Ihr Zutun nach und zeigen bis dahin keine Zahlen, nie die eines vorherigen Crawls.
- Keine vermeidbare Wartezeit: OpenSpider zählt den Endstand jetzt einschließlich der Änderungen durch die automatische Crawl-Analyse, bevor es das Ende des Crawls meldet. Das Ergebnis der automatischen Analyse erscheint in der Statusleiste zusammen mit dem Endstatus, nicht davor. Nach einer Ruhephase zeigt die Statusleiste eine Änderung sofort statt eine Viertelsekunde später; sie aktualisiert weiterhin höchstens viermal pro Sekunde.
- „Übersicht“ beim Crawl-Start: Wenn Sie kurz nach dem Start von OpenSpider „Übersicht“ in der Navigation über den Tabs gewählt hatten, konnte ein Crawl-Start wieder zu den Tabs wechseln. Das trat vor allem unter macOS auf. Die Wahl bleibt jetzt erhalten.
- Gespeicherte Oberflächeneinstellungen: Das Speichern des Fensterlayouts, zum Beispiel nachdem Sie die Seitenleiste verbreitert hatten, konnte eine im selben Moment gespeicherte Oberflächeneinstellung überschreiben, etwa die Wahl „Übersicht“. OpenSpider behält jetzt beide.
- Crawl-Aufbewahrung: Nach einer Änderung unter Einstellungen → Crawls konnte eine anstehende Aufräumung noch nach der Einstellung löschen, die beim Auslösen galt, zum Beispiel nachdem Sie wieder auf „Nie automatisch löschen“ gestellt hatten. Zwei schnelle Änderungen hintereinander konnten außerdem die ältere für die stündliche Aufräumung gelten lassen. Jede Aufräumung liest jetzt beim Beginn die gespeicherten Einstellungen. Mit „Nie automatisch löschen“, der Voreinstellung, läuft im Hintergrund keine Aufräumung.
- Beenden während der Crawl-Aufbewahrung: Beenden Sie OpenSpider, während die automatische Aufbewahrung läuft, wartet OpenSpider jetzt auf den laufenden Schritt, höchstens 5 Sekunden, und lässt noch nicht begonnene Schritte aus.

## [1.0.3] - 2026-11-29

OpenSpider 1.0.3 fixes two errors that have existed since 1.0.0, one in the main table and one in dialogs, and improves how AI assistants see the built-in MCP server. Crawling, analysis and exports otherwise work as in 1.0.1. A version 1.0.2 was not released; its changes are part of this version.

- The error in the main table: right after you started a crawl, opened a saved crawl or cleared the current one, the table still showed the rows of the previous crawl for a moment, and they could be selected. If you then chose "Remove" or "Re-crawl", the action could hit a different URL in the new crawl. This needed a click within that short moment and a new crawl that was already finished, for example a small or a saved one.
- The table: the rows of the previous crawl now disappear as soon as you start, open or clear a crawl. A selection made in the new crawl stays when its first data arrives.
- Protection in the core: "Remove", "Re-crawl", API requests for selected URLs and the export of detail data now state which crawl the selection comes from. If that crawl is no longer the open one, OpenSpider changes nothing and shows the message "The selected rows belong to a crawl that is no longer open. Nothing was changed."
- Dialogs: if you pressed Escape right after a dialog opened, for example in the export dialog after its keyboard shortcut, the key press could be lost and the dialog stayed open. Escape now closes the topmost open dialog, no matter where the keyboard focus is. If a question lies on top of a dialog, each Escape closes one level. A search field or an open selection list inside a dialog still handles Escape first.
- MCP tool hints: every MCP tool now has a title and states whether it only reads data. `crawl_status` is marked as read-only, `stop_crawl` as the one tool that ends a crawl for good. Assistants such as Claude use these hints to decide when to ask before calling a tool. The permission classes in OpenSpider's MCP settings are unchanged: by default only the read tools are available.
- English MCP descriptions: tool descriptions, parameter descriptions and the server's notes to the assistant are now English throughout; five tools had German descriptions before. The tool table under MCP in the app and the downloadable tool description show the same English texts in every interface language. The note that content from crawled pages is data and never an instruction stays in place, now in English.

### Deutsch

OpenSpider 1.0.3 behebt zwei Fehler, die seit 1.0.0 bestehen, einen in der Haupttabelle und einen in Dialogen, und verbessert, wie KI-Assistenten den eingebauten MCP-Server sehen. Crawlen, Analyse und Exporte arbeiten sonst wie in 1.0.1. Eine Version 1.0.2 ist nicht erschienen; ihre Änderungen sind in dieser Version enthalten.

- Der Fehler in der Haupttabelle: Direkt nachdem Sie einen Crawl gestartet, einen gespeicherten Crawl geöffnet oder den aktuellen geleert hatten, zeigte die Tabelle kurz noch die Zeilen des vorherigen Crawls, und sie ließen sich markieren. Wählten Sie dann „Entfernen“ oder „Erneut crawlen“, konnte die Aktion eine andere URL im neuen Crawl treffen. Dafür brauchte es einen Klick in diesem kurzen Moment und einen neuen Crawl, der schon fertig war, zum Beispiel einen kleinen oder einen gespeicherten.
- Die Tabelle: Die Zeilen des vorherigen Crawls verschwinden jetzt, sobald Sie einen Crawl starten, öffnen oder leeren. Eine Auswahl im neuen Crawl bleibt erhalten, wenn dessen erste Daten eintreffen.
- Absicherung im Kern: „Entfernen“, „Erneut crawlen“, API-Abrufe für markierte URLs und der Export von Detaildaten nennen jetzt den Crawl, aus dem die Auswahl stammt. Ist dieser Crawl nicht mehr der geöffnete, ändert OpenSpider nichts und zeigt die Meldung „Die markierten Zeilen gehören zu einem Crawl, der nicht mehr geöffnet ist. Es wurde nichts geändert.“
- Dialoge: Wenn Sie direkt nach dem Öffnen eines Dialogs Escape drückten, zum Beispiel im Export-Dialog nach dessen Tastenkürzel, konnte der Tastendruck verloren gehen und der Dialog blieb offen. Escape schließt jetzt den obersten offenen Dialog, egal wo der Tastaturfokus liegt. Liegt eine Rückfrage über einem Dialog, schließt jedes Escape eine Ebene. Ein Suchfeld oder eine geöffnete Auswahlliste im Dialog verarbeitet Escape weiterhin zuerst.
- MCP-Werkzeug-Hinweise: Jedes MCP-Werkzeug hat jetzt einen Titel und gibt an, ob es nur Daten liest. `crawl_status` ist als nur lesend gekennzeichnet, `stop_crawl` als das eine Werkzeug, das einen Crawl endgültig beendet. Assistenten wie Claude nutzen diese Hinweise, um zu entscheiden, wann sie vor einem Aufruf nachfragen. Die Freigabeklassen in den MCP-Einstellungen von OpenSpider sind unverändert: Standardmäßig stehen nur die lesenden Werkzeuge bereit.
- Englische MCP-Beschreibungen: Werkzeugbeschreibungen, Parameterbeschreibungen und die Hinweise des Servers an den Assistenten sind jetzt durchgehend englisch; bisher hatten fünf Werkzeuge deutsche Beschreibungen. Die Werkzeugtabelle unter MCP in der App und die herunterladbare Werkzeugbeschreibung zeigen in jeder Oberflächensprache dieselben englischen Texte. Der Hinweis, dass Inhalte gecrawlter Seiten Daten sind und nie Anweisungen, bleibt erhalten, jetzt auf Englisch.

## [1.0.1] - 2026-11-25

OpenSpider 1.0.1 adds the choice between a stable and a beta update channel and updates third-party libraries. Crawling, analysis and exports work as in 1.0.0.

- Update channel: Settings → Updates has the new setting "Update channel" with "Stable (recommended)" and "Beta". An installed stable version such as 1.0.1 starts on the stable channel and stays there unless you change it. The stable channel only receives finished versions with fixes.
- Beta channel: beta versions bring new features earlier and may contain bugs. On the beta channel you also receive every newer stable version. The change takes effect with the next update check.
- Back to stable: if you switch from Beta to Stable while a beta version is installed, OpenSpider stays on that version until a newer stable version is released. Nothing is downgraded.
- Libraries: the libraries for the Excel export, for ZIP archives, for e-mail delivery and for URL handling were updated. This closes security advisories that were reported for the previous versions of these libraries.

### Deutsch

OpenSpider 1.0.1 bringt die Wahl zwischen einem stabilen und einem Beta-Update-Kanal und aktualisiert fremde Bibliotheken. Crawlen, Analyse und Exporte arbeiten wie in 1.0.0.

- Update-Kanal: Unter Einstellungen → Updates gibt es die neue Einstellung „Update-Kanal“ mit „Stabil (empfohlen)“ und „Beta“. Eine installierte stabile Version wie 1.0.1 startet im stabilen Kanal und bleibt dort, solange Sie nichts ändern. Der stabile Kanal erhält nur fertige Versionen mit Korrekturen.
- Beta-Kanal: Beta-Versionen bringen neue Funktionen früher und können Fehler enthalten. Im Beta-Kanal erhalten Sie auch jede neuere stabile Version. Die Änderung gilt ab der nächsten Update-Prüfung.
- Zurück zu Stabil: Wer von Beta auf Stabil wechselt, während eine Beta-Version installiert ist, bleibt auf dieser Version, bis eine neuere stabile Version erscheint. Es wird nichts zurückgestuft.
- Bibliotheken: Die Bibliotheken für den Excel-Export, für ZIP-Archive, für den E-Mail-Versand und für die URL-Verarbeitung wurden aktualisiert. Damit sind Sicherheitshinweise geschlossen, die für die bisherigen Versionen dieser Bibliotheken gemeldet waren.

## [1.0.0] - 2026-11-20

OpenSpider 1.0 is the first stable release. Compared with the release candidate it fixes PageSpeed with a local Lighthouse and a wrong crash notice after updates on Windows.

- PageSpeed, source "Local": connecting and crawling now work without an API key. Before, the connection asked for a key even though the local source does not need one, and the crawl did not run Lighthouse on this computer. Choose "Local (Lighthouse on this computer)" under API Access › PageSpeed Insights and enter the full path to the installed Lighthouse command line in the new field "Lighthouse path": on macOS and Linux the output of "which lighthouse", on Windows the file "lighthouse\cli\index.js" in the global npm folder. The path is required; without it the status shows "Lighthouse runtime not found". Field data from CrUX is only available with the source "Remote".
- PageSpeed, source "Local", on Windows: the starters "lighthouse.cmd", "lighthouse.bat" and "lighthouse.ps1" are accepted as path and resolved to the Lighthouse program itself.
- Updates on Windows: after an update had been installed, the next start could report that OpenSpider had not been closed properly and offer a crash report. The update now ends the session in an orderly way. If the installer does not start, for example because the permission prompt was cancelled, a real crash afterwards is still detected.

Known limitations:

- After the update to 1.0 the crash notice can appear once more on Windows, because the update is still installed by the previous version. It can be dismissed; nothing was lost.
- PageSpeed, source "Local": OpenSpider needs an installed Lighthouse and an installed Chrome; neither is included. If Chrome is missing, the row only shows "LIGHTHOUSE_CRASHED" with exit code 1.
- PageSpeed, source "Local": one Lighthouse run at a time with a time limit of 90 seconds per URL; neither can be changed yet. Pages behind HTTP authentication cannot be measured locally, because the login from the crawl configuration does not reach Lighthouse.

### Deutsch

OpenSpider 1.0 ist die erste stabile Version. Gegenüber dem Release-Kandidaten behebt sie PageSpeed mit lokalem Lighthouse und einen falschen Absturzhinweis nach Updates unter Windows.

- PageSpeed, Quelle „Lokal“: Verbinden und Crawlen funktionieren jetzt ohne API-Schlüssel. Bisher verlangte die Verbindung einen Schlüssel, obwohl die lokale Quelle keinen braucht, und der Crawl ließ Lighthouse nicht auf diesem Rechner laufen. Unter API-Zugriff › PageSpeed Insights „Lokal (Lighthouse auf diesem Rechner)“ wählen und im neuen Feld „Pfad zu Lighthouse“ den vollständigen Pfad zur installierten Lighthouse-Kommandozeile eintragen: unter macOS und Linux die Ausgabe von „which lighthouse“, unter Windows die Datei „lighthouse\cli\index.js“ im globalen npm-Ordner. Der Pfad ist nötig; ohne ihn meldet der Status, dass die Lighthouse-Laufzeit nicht gefunden wurde. CrUX-Felddaten gibt es nur mit der Quelle „Remote“.
- PageSpeed, Quelle „Lokal“, unter Windows: Die Starter „lighthouse.cmd“, „lighthouse.bat“ und „lighthouse.ps1“ werden als Pfad angenommen und auf das eigentliche Lighthouse-Programm aufgelöst.
- Updates unter Windows: Nach einem installierten Update konnte der nächste Start melden, OpenSpider sei nicht ordentlich beendet worden, und einen Absturzbericht anbieten. Das Update beendet die Sitzung jetzt ordentlich. Startet der Installer nicht, zum Beispiel weil die Rechteabfrage abgebrochen wurde, wird ein echter Absturz danach weiterhin erkannt.

Bekannte Einschränkungen:

- Nach dem Update auf 1.0 kann der Absturzhinweis unter Windows noch einmal erscheinen, weil das Update noch von der vorherigen Version installiert wird. Er lässt sich schließen; es ist nichts verloren gegangen.
- PageSpeed, Quelle „Lokal“: OpenSpider braucht ein installiertes Lighthouse und ein installiertes Chrome; beides ist nicht enthalten. Fehlt Chrome, zeigt die Zeile nur „LIGHTHOUSE_CRASHED“ mit Exit-Code 1.
- PageSpeed, Quelle „Lokal“: ein Lighthouse-Lauf zur gleichen Zeit mit einem Zeitlimit von 90 Sekunden je URL; beides lässt sich noch nicht ändern. Seiten hinter HTTP-Authentifizierung lassen sich lokal nicht messen, weil die Anmeldung aus der Crawl-Konfiguration Lighthouse nicht erreicht.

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
