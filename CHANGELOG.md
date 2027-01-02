# Changelog

## [Unreleased]

- Frühe Beta für SEO-Agenturen in Vorbereitung. Plattform-Smoke, Archiv-Kompatibilität und noch offene M2-Parität bleiben vor der Freigabe zu prüfen.

## [1.2.0-beta.1] - 2027-01-02

This is the beta of OpenSpider 1.2, for everyone who wants to try the new version early.

OpenSpider 1.2 makes crawls more robust when a server stops responding, adds new checks and exports, and extends the AI features from single pages to the whole website: similar pages, internal links, redirects and an action plan. The AI features still need your own account with an AI provider or a local model, and nothing is sent before you have given your consent. Please also read "What changes for you" below, because some defaults behave differently from 1.1.

New for crawling:

- Hosts that stop responding: if a host gives no response for 60 seconds and at least 5 requests in a row have failed, the crawl pauses this host and keeps its URLs waiting instead of saving them all as "no response". Other hosts continue. OpenSpider checks the host again, first after 30 seconds and then at growing intervals, and continues by itself. After 30 minutes it gives up on the host. A banner offers "Check Now", "Resume" and "Give Up on Host". 4xx and 5xx responses count as a response and do not trigger the pause. The settings are under Configuration → Speed → "Hosts that do not respond".
- Recheck errors: Crawl Analysis → "Recheck Errors…" fetches the 4xx, 5xx and "no response" URLs of a finished or paused crawl again, if you like together with the pages that link to them. The result shows what is fixed, what is no longer linked and what still fails.
- Do not follow certain links: under Configuration → Link positions, "Do not follow" excludes links by their position, for example the footer or a filter navigation, or by a part of their link path. A pattern can name exceptions. A preview shows what a rule matches, and a filter lists the links that were not followed.
- Wait until the page is quiet: with JavaScript rendering, "Wait after load" can now be set to "Until the page is quiet (network idle)" instead of a fixed time. The JavaScript tab shows how long OpenSpider waited per page and which pages reached the limit.
- XML sitemaps: the crawl configuration now has fields for sitemaps, among them "Crawl these sitemaps". Relative entries such as /sitemap.xml are allowed, and a preview shows the address that will be fetched.

New for analysis and exports:

- "Social" tab: Open Graph and X card data of every page, with checks for missing or incomplete tags and for the preview images (status, format, dimensions, file size). "All Social Images" exports the images with their pages.
- Adjust issues: under Configuration → Issues you change the type and priority of an issue or turn it off. This applies at once, without a new crawl, and also in exports, on the command line and over MCP. The issues list in the sidebar has the same actions in its context menu and shows all issues or only those turned off on request.
- Pages as Markdown: the "Source" detail tab shows a page as Markdown, to copy or to save as .md, on request only the content area. The bulk export "All Page Markdown" writes one file per page and an index. Both need stored HTML.
- New checks: hreflang with a self reference only, hreflang language that differs from the HTML lang, links with empty anchor tags, and images without a title attribute (off by default).
- Finding things faster: the overview in the sidebar has a search field for filters, and comparison columns say clearly whether a value is current, previous or the change. Help → "What’s new" shows the changes of the installed version.

New with AI (only with your own account or a local model, and after your consent):

- Similar and off-topic pages: "Compute embeddings" in the Content tab finds pages with very similar meaning and pages that do not fit the rest of the website. In addition there is a semantic search in the sidebar and the diagram "Content clusters". This is off by default and needs "Store AI inputs" or stored HTML. The text of the pages goes to the provider you choose.
- Internal link suggestions: View → "Internal link suggestions…" proposes links between pages that belong together, with source, target, anchor text and the sentence. You accept or reject them and export the list. This needs embeddings.
- Redirect mapping: View → "Redirect mapping…" assigns the URLs of an old website to those of the new one for a relaunch, from a crawl file or a TXT or CSV list. "Map without AI" works with rules only. You review uncertain matches; before the export, OpenSpider looks for chains and loops. The export is an Apache .htaccess file, an nginx configuration or CSV.
- Ask the crawl: in this sidebar panel you ask a question about the crawl in your own words. The AI writes a database query that you can read and change; it runs on your computer. You open the result as a filter view, save it as a segment, export it or keep the query for later. Example values from the crawl are sent only if you allow it.
- Audit and action plan: View → "Audit and action plan…" creates a report in English or German as HTML, PDF, Word or Markdown, with your logo and color. The numbers come from the crawl; the AI writes only the texts.
- Your own prompts: under Configuration → "AI prompts" you run prompts on the page text, the HTML, extracted values or an image, each with its own column in the new "AI" tab. A library contains templates for alt texts, page language, search intent, meta descriptions and more. You can test prompts first and exchange them as a file.
- AI questions: you now create your own questions in a form; JSON is still possible. "Test question…" tries a question on single URLs, and answers can become segments. New in the library: content quality, sensitive topics such as health and finance (YMYL), page language compared with HTML lang and with hreflang, and whether an alt text describes its image.
- AI suggestions: in addition to titles and meta descriptions, OpenSpider now proposes H1 headings and alt texts. For alt texts the AI sees the image; OpenSpider fetches it for this purpose and does not store it. "Check implementation…" compares accepted suggestions with a later crawl.
- Providers: new are Google Gemini and up to five endpoints of your own with an OpenAI-compatible interface, for example Azure OpenAI or LM Studio.
- Cost and budget: if the price of a model is unknown, the cost is shown as unknown and not as 0. Answers that were paid for but could not be saved count towards the budget, and a run stops after three of them in a row, with a message.

New for automation:

- AI on the command line and in scheduled tasks: the CLI and tasks run AI questions, suggestions, prompts and embeddings with a budget. "--ai-consent" gives the consent on computers without the app, so AI questions now also work on Linux and in Docker.
- AI agents over MCP: "diagnose_crawl" examines a crawl and explains why pages are missing or a crawl ended early; it only reads. With AI turned on, four more tools run AI questions, suggestions, redirect mapping and link suggestions. They first return a cost estimate, and consent can only be given in the app.
- Pause from the app: you can pause and resume crawls that another process runs, for example a scheduled task or the command line. A run paused for more than 24 hours is ended; you can change this time.
- Manage crawls on the command line: list, rename, move and delete crawls and projects, with JSON output on request. In the app you can now delete a project.
- Configuration as JSON: configuration profiles can be loaded and saved as JSON as well as TOML, and "--convert-config" converts between the two. Comments are lost in the conversion.
- Protection of internal addresses: with "--private-targets block" the command line never opens a connection to localhost, private networks or similar addresses while crawling. "--allow-private-host" names exceptions. The default is unchanged ("allow"). This cannot be combined with a proxy.
- Limits for very large websites: a configuration file or "--set" can limit the number of URLs per address pattern, external URLs and images, scripts and stylesheets, and detect endless URL spaces. All these limits are off by default, and there are no fields for them in the app yet.

New: Cloud Crawl with evnxt (optional):

- Send a crawl to evnxt: if you have an account with the evnxt service, you connect it with an API key under Configuration → API access. After that, "Send to the cloud…" in "Manage crawls…" transfers a finished crawl. The crawl itself always runs on your computer, and without your action nothing is sent. Scheduled tasks send only if you turn this on for the task.
- What is sent: before the first transfer, a dialog lists the recipient, what is sent and what is not. A cleaned copy is sent with results, page source and selected response headers. Cookies, access data, the link table, screenshots and AI results are not included. The crawl must have been run with stored HTML and response headers. List crawls cannot be sent.
- OpenSpider works completely without this account. Without a connection, all you see of it is the entry under API access.

What changes for you:

- Your own HTTP headers: until now OpenSpider also sent your own headers and the language setting to other hosts in some cases, for example with their robots.txt, their sitemaps and canonicals to other domains. They now go only to the website you crawl, and in list mode to the hosts of the list. With JavaScript rendering, the language setting still goes to every host the page loads. Every redirect is checked separately. If another host needs a header, for example a CDN, enter it under "Treat these CDNs as internal" in the configuration.
- Lighthouse on your computer: your own headers are no longer passed on by default, because Lighthouse sends them to every host a page loads. If a staging website needs them, turn on "Send your own headers to Lighthouse" under API access → PageSpeed Insights. Logins from the authentication profiles are not passed on; for Basic Auth you need your own "Authorization" header.
- User name and password in the start URL: with an address like https://user:password@example.com, OpenSpider removes the access data before the start and tells you once. Please enter logins under Configuration → Authentication.
- More requests: the crawl now fetches the preview images named in Open Graph and X card tags, each image once, also from other hosts. They do not count as crawled URLs. You turn this off with "Check social images" under Configuration → Extraction.
- Different issue numbers: because of the new checks, the number of issues can be higher than in 1.1, even if the website has not changed.
- Ollama cloud models: models that Ollama runs in its cloud no longer count as local. They need their own consent, and their cost is shown as unknown because Ollama bills it.
- Crawl files and going back to 1.1: when the app opens a crawl file from 1.1, it converts the file and first saves a copy next to it with the ending ".v6.bak.ospider". OpenSpider 1.1 cannot open the converted file, but it can open the copy. The copy needs as much space as the original and is not shown in "Manage crawls…". The command line leaves the original unchanged with "--load-crawl". If you use both versions side by side, work with copies.

This version also fixes the following errors:

- AI results were lost if another step wrote to the crawl file at the same time. OpenSpider now waits for the file.
- The overview appears much faster for large crawls with around 100,000 URLs.
- A copied crawl file could not be opened after the original.
- At the end of a crawl, the status bar now says "Finishing crawl" while only the last data is being written.
- Issues with a size limit show the limit in MB instead of bytes.
- Crawl files of pages with very many image variants, for example in shops, are smaller, because the list of resources per page is no longer stored twice. This applies to new crawls. The exports for mixed content and protocol-relative links are much faster for such pages.

Known limitations:

- Stopping crawls of another process: crawls that another process runs can be paused and resumed in the app, but not stopped.
- PDF of the action plan: this format needs the Chromium browser that is also used for JavaScript rendering. The other formats do not.
- AI on the command line: the cheaper batch processing of the providers ("--ai-batch on") is not supported yet.

### Deutsch

Das ist die Beta von OpenSpider 1.2, für alle, die die neue Version vorab ausprobieren möchten.

OpenSpider 1.2 macht Crawls robuster, wenn ein Server nicht mehr antwortet, bringt neue Prüfungen und Exporte und erweitert die KI-Funktionen von der einzelnen Seite auf die ganze Website: ähnliche Seiten, interne Links, Weiterleitungen und ein Maßnahmenplan. Die KI-Funktionen brauchen weiterhin Ihr eigenes Konto bei einem KI-Anbieter oder ein lokales Modell, und ohne Ihre Einwilligung geht nichts hinaus. Bitte lesen Sie auch „Was sich für Sie ändert“ weiter unten, denn einiges verhält sich ab Werk anders als in 1.1.

Neu beim Crawlen:

- Hosts, die nicht mehr antworten: Antwortet ein Host 60 Sekunden lang nicht und sind mindestens 5 Abrufe in Folge gescheitert, pausiert der Crawl diesen Host. Dessen URLs warten dann, statt alle als „keine Antwort“ gespeichert zu werden. Andere Hosts laufen weiter. OpenSpider prüft den Host erneut, zuerst nach 30 Sekunden, dann in wachsenden Abständen, und macht von selbst weiter. Nach 30 Minuten gibt der Crawl den Host auf. Ein Banner bietet „Jetzt prüfen“, „Fortsetzen“ und „Host aufgeben“. 4xx- und 5xx-Antworten gelten als Antwort und lösen keine Pause aus. Die Einstellungen stehen unter Konfiguration → Geschwindigkeit → „Nicht antwortende Hosts“.
- Fehler erneut prüfen: Crawl-Analyse → „Fehler erneut prüfen…“ ruft die URLs mit 4xx, 5xx und „keine Antwort“ eines beendeten oder pausierten Crawls noch einmal ab, auf Wunsch samt den Seiten, die auf sie verlinken. Das Ergebnis zeigt, was behoben ist, was nicht mehr verlinkt ist und was weiterhin Fehler liefert.
- Bestimmten Links nicht folgen: Unter Konfiguration → Linkpositionen schließt „Nicht verfolgen“ Links nach ihrer Position aus, zum Beispiel im Footer oder in einer Filternavigation, oder nach einem Teil ihres Linkpfads. Ein Muster kann Ausnahmen nennen. Eine Vorschau zeigt die Treffer einer Regel, und ein Filter listet die nicht verfolgten Links.
- Warten, bis die Seite ruhig ist: Beim JavaScript-Rendering lässt sich „Warten nach dem Laden“ jetzt auf „Bis die Seite ruhig ist (Netzwerkruhe)“ stellen statt auf eine feste Zeit. Der Tab „JavaScript“ zeigt je Seite, wie lange OpenSpider gewartet hat und welche Seiten die Grenze erreicht haben.
- XML-Sitemaps: Die Crawl-Konfiguration hat jetzt Felder für Sitemaps, darunter „Diese Sitemaps crawlen“. Relative Angaben wie /sitemap.xml sind erlaubt, und eine Vorschau zeigt die Adresse, die abgerufen wird.

Neu bei Auswertung und Export:

- Tab „Social“: Open-Graph- und X-Card-Daten jeder Seite, mit Prüfungen auf fehlende oder unvollständige Angaben und für die Vorschaubilder (Status, Format, Maße, Dateigröße). „Alle Vorschaubilder“ exportiert die Bilder mit ihren Seiten.
- Befunde anpassen: Unter Konfiguration → Befunde ändern Sie Typ und Priorität eines Befunds oder schalten ihn ab. Das wirkt sofort, ohne neuen Crawl, auch in Exporten, auf der Kommandozeile und über MCP. Die Befundliste in der Seitenleiste bietet dieselben Aktionen im Kontextmenü und zeigt auf Wunsch alle oder nur die abgeschalteten Befunde.
- Seiten als Markdown: Der Detail-Tab „Quelltext“ zeigt eine Seite als Markdown, zum Kopieren oder Speichern als .md, auf Wunsch nur den Inhaltsbereich. Der Bulk-Export „Alle Seiten als Markdown“ schreibt je Seite eine Datei und dazu ein Verzeichnis. Beides braucht gespeichertes HTML.
- Neue Prüfungen: Hreflang nur mit Selbstreferenz, Hreflang-Sprache weicht von HTML-lang ab, leere Link-Elemente und Bilder ohne Title-Attribut (ab Werk aus).
- Schneller finden: Die Übersicht in der Seitenleiste hat ein Suchfeld für Filter, und Vergleichsspalten sagen eindeutig, ob ein Wert aktuell, vorher oder die Änderung ist. Hilfe → „Neuigkeiten“ zeigt die Änderungen der installierten Version.

Neu mit KI (nur mit eigenem Konto oder lokalem Modell und nach Ihrer Einwilligung):

- Ähnliche und themenfremde Seiten: „Embeddings berechnen“ im Tab „Inhalt“ findet Seiten mit sehr ähnlicher Bedeutung und Seiten, die nicht zum Rest der Website passen. Dazu kommen eine semantische Suche in der Seitenleiste und das Diagramm „Content-Cluster“. Das ist ab Werk aus und braucht „KI-Eingaben speichern“ oder gespeichertes HTML. Der Text der Seiten geht an den Anbieter, den Sie wählen.
- Interne Linkvorschläge: Ansicht → „Interne Linkvorschläge…“ schlägt Links zwischen Seiten vor, die zusammengehören, mit Quelle, Ziel, Linktext und Satz. Sie übernehmen oder verwerfen die Vorschläge und exportieren die Liste. Dafür sind Embeddings nötig.
- Redirect-Mapping: Ansicht → „Redirect-Mapping…“ ordnet für einen Relaunch den URLs der alten Website die der neuen zu, aus einer Crawl-Datei oder einer TXT- oder CSV-Liste. „Ohne KI zuordnen“ arbeitet nur mit Regeln. Unsichere Treffer prüfen Sie selbst; vor dem Export sucht OpenSpider nach Ketten und Schleifen. Der Export ist eine Apache-.htaccess-Datei, eine nginx-Konfiguration oder CSV.
- Frag den Crawl: In diesem Bereich der Seitenleiste stellen Sie eine Frage zum Crawl in eigenen Worten. Die KI schreibt dazu eine Datenbankabfrage, die Sie lesen und ändern können; ausgeführt wird sie auf Ihrem Rechner. Das Ergebnis öffnen Sie als Filteransicht, speichern es als Segment, exportieren es oder heben die Abfrage auf. Beispielwerte aus dem Crawl gehen nur mit, wenn Sie es erlauben.
- Audit und Maßnahmenplan: Ansicht → „Audit und Maßnahmenplan…“ erstellt einen Bericht auf Deutsch oder Englisch als HTML, PDF, Word oder Markdown, mit Ihrem Logo und Ihrer Farbe. Die Zahlen stammen aus dem Crawl, die KI schreibt nur die Texte.
- Eigene Prompts: Unter Konfiguration → „KI-Prompts“ wenden Sie Prompts auf den Seitentext, das HTML, extrahierte Werte oder ein Bild an, jeder mit eigener Spalte im neuen Tab „KI“. Eine Bibliothek enthält Vorlagen für Alt-Texte, Seitensprache, Suchintention, Meta Descriptions und mehr. Prompts lassen sich vorher testen und als Datei austauschen.
- KI-Fragen: Eigene Fragen legen Sie jetzt in einem Formular an; JSON geht weiterhin. „Frage testen…“ probiert eine Frage an einzelnen URLs aus, und aus Antworten können Segmente werden. Neu in der Bibliothek: Inhaltsqualität, heikle Themen wie Gesundheit und Finanzen (YMYL), Seitensprache im Vergleich mit HTML-lang und mit Hreflang, und ob ein Alt-Text sein Bild beschreibt.
- KI-Vorschläge: Neben Titles und Meta Descriptions schlägt OpenSpider jetzt auch H1-Überschriften und Alt-Texte vor. Für Alt-Texte sieht die KI das Bild; OpenSpider ruft es dafür ab und speichert es nicht. „Umsetzung prüfen…“ vergleicht übernommene Vorschläge mit einem späteren Crawl.
- Anbieter: Neu sind Google Gemini und bis zu fünf eigene Endpunkte mit OpenAI-kompatibler Schnittstelle, zum Beispiel Azure OpenAI oder LM Studio.
- Kosten und Budget: Ist der Preis eines Modells unbekannt, steht dort „unbekannt“ und nicht 0. Bezahlte Antworten, die sich nicht speichern ließen, zählen zum Budget, und nach drei solchen Antworten in Folge endet ein Lauf mit einer Meldung.

Neu für die Automatisierung:

- KI auf der Kommandozeile und in geplanten Aufgaben: CLI und Aufgaben führen KI-Fragen, Vorschläge, Prompts und Embeddings mit einem Budget aus. „--ai-consent“ erteilt die Einwilligung auf Rechnern ohne App; damit funktionieren KI-Fragen jetzt auch unter Linux und in Docker.
- KI-Agenten über MCP: „diagnose_crawl“ untersucht einen Crawl und erklärt, warum Seiten fehlen oder ein Crawl früh endete; das Werkzeug liest nur. Ist die KI eingeschaltet, kommen vier Werkzeuge für KI-Fragen, Vorschläge, Redirect-Mapping und Linkvorschläge dazu. Sie nennen zuerst die erwarteten Kosten, und die Einwilligung geht nur in der App.
- Aus der App pausieren: Crawls, die ein anderer Prozess führt, zum Beispiel eine geplante Aufgabe oder die Kommandozeile, lassen sich pausieren und fortsetzen. Ein länger als 24 Stunden pausierter Lauf wird beendet; die Zeit ist einstellbar.
- Crawls auf der Kommandozeile verwalten: Crawls und Projekte auflisten, umbenennen, verschieben und löschen, auf Wunsch mit JSON-Ausgabe. In der App lässt sich jetzt auch ein Projekt löschen.
- Konfiguration als JSON: Konfigurationsprofile lassen sich außer als TOML auch als JSON laden und speichern, „--convert-config“ wandelt zwischen beiden um. Kommentare gehen dabei verloren.
- Schutz interner Adressen: Mit „--private-targets block“ öffnet die Kommandozeile beim Crawlen keine Verbindung zu localhost, privaten Netzen und ähnlichen Adressen. „--allow-private-host“ nennt Ausnahmen. Der Standard bleibt gleich („allow“). Mit einem Proxy geht das nicht zusammen.
- Grenzen für sehr große Websites: Eine Konfigurationsdatei oder „--set“ kann die Zahl der URLs je Adressmuster, der externen URLs und der Bilder, Skripte und Stylesheets begrenzen und endlose URL-Räume erkennen. Alle diese Grenzen sind ab Werk aus, und in der App gibt es dafür noch keine Felder.

Neu: Cloud Crawl mit evnxt (freiwillig):

- Einen Crawl an evnxt senden: Haben Sie ein Konto beim Dienst evnxt, verbinden Sie es mit einem API-Schlüssel unter Konfiguration → API-Zugänge. Danach überträgt „An die Cloud senden…“ in „Crawls verwalten…“ einen fertigen Crawl. Der Crawl selbst läuft immer auf Ihrem Rechner, und ohne Ihr Zutun wird nichts gesendet. Geplante Aufgaben senden nur, wenn Sie das bei der Aufgabe einschalten.
- Was gesendet wird: Vor der ersten Übertragung nennt ein Dialog den Empfänger und was gesendet wird und was nicht. Übertragen wird eine bereinigte Kopie mit Ergebnissen, Quelltext und ausgewählten Antwort-Headern. Cookies, Zugangsdaten, die Linktabelle, Screenshots und KI-Ergebnisse sind nicht enthalten. Der Crawl muss mit gespeichertem HTML und gespeicherten Antwort-Headern gelaufen sein. Listen-Crawls lassen sich nicht senden.
- OpenSpider funktioniert vollständig ohne dieses Konto. Ohne Verbindung sehen Sie davon nur den Eintrag unter API-Zugänge.

Was sich für Sie ändert:

- Eigene HTTP-Header: Bisher schickte OpenSpider Ihre eigenen Header und die Spracheinstellung in einigen Fällen auch an andere Hosts, zum Beispiel mit deren robots.txt, deren Sitemaps und bei Canonicals auf andere Domains. Jetzt gehen sie nur noch an die gecrawlte Website, im Listenmodus an die Hosts der Liste. Beim JavaScript-Rendering geht die Spracheinstellung weiter an alle Hosts, von denen die Seite etwas lädt. Jede Weiterleitung wird einzeln geprüft. Braucht ein anderer Host einen Header, etwa ein CDN, tragen Sie ihn in der Konfiguration unter „Diese CDNs als intern behandeln“ ein.
- Lighthouse auf dem eigenen Rechner: Eigene Header werden ab Werk nicht mehr weitergegeben, weil Lighthouse sie an jeden Host schickt, von dem eine Seite etwas lädt. Braucht eine Staging-Website sie, schalten Sie unter API-Zugänge → PageSpeed Insights „Eigene Header an Lighthouse senden“ ein. Anmeldungen aus den Authentifizierungsprofilen gehen nicht mit; für Basic Auth brauchen Sie einen eigenen Header „Authorization“.
- Benutzername und Kennwort in der Start-URL: Bei einer Adresse wie https://user:password@example.com entfernt OpenSpider die Zugangsdaten vor dem Start und weist einmal darauf hin. Bitte tragen Sie Anmeldungen unter Konfiguration → Authentifizierung ein.
- Mehr Abrufe: Der Crawl ruft jetzt die Vorschaubilder ab, die in Open-Graph- und X-Card-Angaben stehen, jedes Bild einmal, auch von anderen Hosts. Sie zählen nicht als gecrawlte URLs. Mit „Social-Bilder prüfen“ unter Konfiguration → Extraktion schalten Sie das ab.
- Andere Befundzahlen: Durch die neuen Prüfungen kann die Zahl der Befunde höher sein als in 1.1, auch wenn sich die Website nicht geändert hat.
- Cloud-Modelle von Ollama: Modelle, die Ollama in seiner Cloud ausführt, gelten nicht mehr als lokal. Sie brauchen eine eigene Einwilligung, und ihre Kosten stehen als unbekannt da, weil Ollama sie abrechnet.
- Crawl-Dateien und zurück zu 1.1: Öffnet die App eine Crawl-Datei aus 1.1, wandelt sie die Datei um und legt vorher eine Kopie mit der Endung „.v6.bak.ospider“ daneben. OpenSpider 1.1 kann die umgewandelte Datei nicht öffnen, die Kopie aber schon. Die Kopie braucht so viel Platz wie das Original und erscheint nicht in „Crawls verwalten…“. Die Kommandozeile lässt das Original bei „--load-crawl“ unverändert. Nutzen Sie beide Versionen nebeneinander, arbeiten Sie mit Kopien.

Außerdem behebt diese Version folgende Fehler:

- KI-Ergebnisse gingen verloren, wenn gleichzeitig ein anderer Schritt in die Crawl-Datei schrieb. OpenSpider wartet jetzt auf die Datei.
- Die Übersicht erscheint bei großen Crawls mit rund 100.000 URLs deutlich schneller.
- Eine kopierte Crawl-Datei ließ sich nach dem Original nicht öffnen.
- Am Ende eines Crawls steht in der Statusleiste jetzt „Crawl wird abgeschlossen“, solange nur noch die letzten Daten geschrieben werden.
- Befunde mit einer Größengrenze nennen die Grenze in MB statt in Bytes.
- Crawl-Dateien von Seiten mit sehr vielen Bildvarianten, zum Beispiel in Shops, sind kleiner, weil die Liste der Ressourcen je Seite nicht mehr doppelt gespeichert wird. Das gilt für neue Crawls. Die Exporte zu Mixed Content und protokollrelativen Links sind bei solchen Seiten deutlich schneller.

Bekannte Einschränkungen:

- Crawls eines anderen Prozesses stoppen: Solche Crawls lassen sich in der App pausieren und fortsetzen, aber nicht stoppen.
- PDF des Maßnahmenplans: Dieses Format braucht den Browser Chromium, den auch das JavaScript-Rendering nutzt. Die anderen Formate brauchen ihn nicht.
- KI auf der Kommandozeile: Die günstigere Stapelverarbeitung der Anbieter („--ai-batch on“) wird noch nicht unterstützt.

## [1.1.4] - 2026-12-28

OpenSpider 1.1.4 fixes problems with AI runs after a restart, with "Re-crawl", with large tables and with slow drives. It contains no new features.

- AI after a restart: OpenSpider knew the models of Anthropic, OpenRouter and Ollama only after you had clicked "Connect". After every restart, AI questions were therefore skipped with "Skipped (no capable model)". The list of models is now loaded before an AI run if it is missing, but only for providers you have allowed for this task. If loading fails, the pages show the reason.
- Local models through Ollama: questions and suggestions were skipped, even right after "Connect", because OpenSpider knew no price for local models. They now run, and the cost is always 0, even if you have entered a price yourself.
- Prices from OpenRouter: if a price becomes known only when the list is loaded and the cost is above your threshold, OpenSpider asks again before it sends anything.
- AI budget: if a model gave an invalid answer, the second attempt was not reserved in the budget. The run could then stop with "Budget exceeded" although plenty of budget was left, or go slightly over the budget. Every attempt now has its own reservation.
- "Re-crawl" of pages that no longer respond: the retries set in the configuration were not carried out, and the old data stayed in the table without a message. The retries now run, and the last result is saved, even if there is no response.
- Large tables: while a large table was being built, deleting, opening, starting and continuing a crawl and quitting the app were blocked. This is no longer the case.
- Slow drives: if a drive wrote very slowly, OpenSpider kept fetching pages, and a crash could then cost more than the last two seconds. It now waits with new requests until the pages already fetched have been saved.

### Deutsch

OpenSpider 1.1.4 behebt Probleme bei KI-Läufen nach einem Neustart, bei „Neu crawlen“, bei großen Tabellen und auf langsamen Laufwerken. Neue Funktionen enthält die Version nicht.

- KI nach einem Neustart: OpenSpider kannte die Modelle von Anthropic, OpenRouter und Ollama erst, nachdem Sie auf „Verbinden“ geklickt hatten. Nach jedem Neustart wurden KI-Fragen deshalb mit „Skipped (no capable model)“ übersprungen. Fehlt die Modellliste, wird sie jetzt vor dem KI-Lauf geladen, aber nur bei Anbietern, denen Sie für diese Aufgabe zugestimmt haben. Schlägt das Laden fehl, steht der Grund bei den Seiten.
- Lokale Modelle über Ollama: Fragen und Vorschläge wurden übersprungen, auch direkt nach „Verbinden“, weil OpenSpider für lokale Modelle keinen Preis kannte. Jetzt laufen sie, und die Kosten sind immer 0, auch wenn Sie selbst einen Preis eingetragen haben.
- Preise von OpenRouter: Wird ein Preis erst mit der Liste bekannt und liegen die Kosten über Ihrer Schwelle, fragt OpenSpider noch einmal nach, bevor etwas gesendet wird.
- KI-Budget: Gab ein Modell eine ungültige Antwort, war der zweite Versuch nicht im Budget reserviert. Der Lauf konnte dann mit „Budget exceeded“ enden, obwohl noch viel Budget übrig war, oder das Budget leicht überschreiten. Jetzt hat jeder Versuch seine eigene Reservierung.
- „Neu crawlen“ bei Seiten, die nicht mehr antworten: Die in der Konfiguration eingestellten Wiederholungen liefen nicht, und die alten Daten blieben ohne Hinweis in der Tabelle. Jetzt laufen die Wiederholungen, und das letzte Ergebnis wird gespeichert, auch wenn keine Antwort kommt.
- Große Tabellen: Während eine große Tabelle aufgebaut wurde, waren Löschen, Öffnen, Starten und Fortsetzen eines Crawls sowie das Beenden der App gesperrt. Das ist nicht mehr so.
- Langsame Laufwerke: Schrieb ein Laufwerk sehr langsam, rief OpenSpider trotzdem weiter Seiten ab; ein Absturz konnte dann mehr als die letzten zwei Sekunden kosten. Jetzt warten neue Abrufe, bis die schon abgerufenen Seiten gespeichert sind.

## [1.1.3] - 2026-12-25

OpenSpider 1.1.3 fixes problems with selected pages in the table, in AI runs and in the size of files. It contains no new features.

- Instruction to the AI: content and the language setting of a crawled page could become part of the instruction to the AI; page content is now sent only as data, and the language only as a checked code.
- API keys in AI answers: if a provider repeated your API key in an answer that did not have the expected format, the key could appear in the error message; it is now masked there.
- "Remove" and "Re-crawl": both now act on exactly the pages that were selected when you started them; after a jump from a visualization, a different page could be removed before.
- Sorting the table: if several pages are selected, all of them now stay selected when you change the sort order.
- AI suggestions for selected pages: with "Select all", and rarely also with individually selected pages, the dialog received only one page; all selected pages now count.
- "Re-crawl" and AI: open and new questions and suggestions now use the new text of the page instead of the text from the first crawl; existing answers stay as they are.
- Confirmation of AI costs: during a crawl, the threshold was checked for each part of the AI run separately, so the total could exceed it without a question; it now counts the whole crawl.
- Error messages from AI providers: they could repeat long passages of the page text that had been sent; they are now one line of at most 300 characters without this text.
- Size of CSS, JavaScript, PDF and other files: "Size (bytes)" always showed 0 unless HTTP headers were stored; the size now appears with the default settings too.
- Clearing a crawl while a table was still loading: OpenSpider could keep the crawl file open, and Windows then refused to delete the file; the file is now released.

### Deutsch

OpenSpider 1.1.3 behebt Probleme mit markierten Seiten in der Tabelle, bei KI-Läufen und bei der Größe von Dateien. Neue Funktionen enthält die Version nicht.

- Anweisung an die KI: Inhalte und die Sprachangabe einer gecrawlten Seite konnten Teil der Anweisung an die KI werden; Seiteninhalte gehen jetzt nur noch als Daten hinaus, die Sprache nur als geprüfter Code.
- API-Schlüssel in KI-Antworten: Wiederholte ein Anbieter Ihren API-Schlüssel in einer Antwort, die nicht das erwartete Format hatte, konnte der Schlüssel in der Fehlermeldung stehen; dort ist er jetzt geschwärzt.
- „Entfernen“ und „Neu crawlen“: Beides wirkt jetzt genau auf die Seiten, die beim Auslösen markiert waren; nach einem Sprung aus einer Visualisierung konnte vorher eine andere Seite entfernt werden.
- Tabelle sortieren: Sind mehrere Seiten markiert, bleiben beim Umsortieren jetzt alle markiert.
- KI-Vorschläge für markierte Seiten: Bei „Alles markieren“, selten auch bei einzeln markierten Seiten, bekam der Dialog nur eine Seite; jetzt gelten alle markierten.
- „Neu crawlen“ und KI: Offene und neue Fragen sowie Vorschläge arbeiten jetzt mit dem neuen Text der Seite statt mit dem Text des ersten Crawls; vorhandene Antworten bleiben, wie sie sind.
- Bestätigung von KI-Kosten: Während eines Crawls wurde die Schwelle für jeden Teil des KI-Laufs einzeln geprüft, die Summe konnte sie also ohne Nachfrage überschreiten; jetzt zählt der ganze Crawl.
- Fehlermeldungen der KI-Anbieter: Sie konnten lange Passagen des gesendeten Seitentexts wiederholen; jetzt sind sie einzeilig, höchstens 300 Zeichen lang und ohne diesen Text.
- Größe von CSS, JavaScript, PDF und anderen Dateien: „Größe (Bytes)“ zeigte immer 0, wenn keine HTTP-Header gespeichert wurden; die Größe erscheint jetzt auch mit den Standardeinstellungen.
- Crawl leeren, während eine Tabelle noch lädt: OpenSpider konnte die Crawl-Datei geöffnet halten, unter Windows ließ sie sich dann nicht löschen; jetzt wird die Datei freigegeben.

## [1.1.2] - 2026-12-23

OpenSpider 1.1.2 fixes problems in AI runs, in subfolder crawls, in JavaScript rendering of pages in the local network and in the protection of crawls started over MCP. It contains no new features. Crawl files keep their format, and your settings stay as they are.

- Requests to AI providers and redirects: if the server of an AI provider answered with a redirect, OpenSpider followed it. The content of the request, and with some providers the API key, could have reached a different server that way. We know of no case in which this was misused. OpenSpider no longer follows redirects when it talks to AI providers; such an answer appears as an error with the status code and is not repeated. If you use Ollama behind an address that redirects, for example from http to https, enter the address it redirects to under Settings → AI → Accounts → Ollama, "Server URL".
- Protection of crawls started over MCP: these crawls do not open private or local addresses unless you allow it. The check did not recognise a private address inside certain IPv6 addresses (IPv4-compatible, NAT64, 6to4) and missed some reserved ranges, such as 192.0.0.0/24. These addresses are now blocked as well. Crawls you start in the app or on the command line are not affected.
- JavaScript rendering of pages on localhost and in the local network: current versions of the browser refused to load scripts, style sheets and other files for such pages, without a message. The rendered page could therefore be incomplete. These files are now loaded. To make this possible, the browser requests the page itself once more, so your server sees one additional request per rendered page. Pages on public addresses are rendered as before and still cannot reach addresses in your network through the browser. If you have entered a proxy manually, or if the crawl was started over MCP, rendering also works as before.
- "Concurrent requests" per AI provider: in the "Advanced" tab of the AI settings, the value could be saved only for Ollama. For Anthropic, OpenAI and OpenRouter it was lost without a message. It is now saved for every provider, and if saving fails, a message appears next to the field. In addition, the value for OpenAI limited every AI run, regardless of the provider. A run now follows the value of the provider it sends requests to.
- Cost of AI answers without usage figures: if a provider did not report how many tokens an answer used, the AI log showed a cost of 0, and the budget did not count the request. OpenSpider now uses its own estimate in this case and marks it as an estimate. If the provider reports the cost but no token numbers, the reported cost applies. Existing log entries do not change.
- Stopping an AI run or pausing its crawl: if a provider had asked OpenSpider to wait, for example after too many requests, the run ended only after this waiting time, and a further request could still be sent. The waiting time now ends at once, and no retry is sent. Requests already on their way are completed. Pages that were waiting stay open and are requested again when you resume the crawl or start the AI run again.
- Crawls limited to a subfolder: links that lead out of the start folder are only checked for their status code. After pausing and resuming, after "Re-crawl" and in crawls with a very long queue, OpenSpider evaluated these pages like pages of the folder and also requested their links. The crawl could therefore cover far more than the folder. Such pages are now only checked in these cases as well. This also applies when you resume a crawl that was paused with an earlier version. Pages that were already crawled by mistake stay in the file; a new crawl gives a clean result.

### Deutsch

OpenSpider 1.1.2 behebt Probleme bei KI-Läufen, bei Ordner-Crawls, beim JavaScript-Rendering von Seiten im lokalen Netz und beim Schutz von Crawls, die über MCP gestartet werden. Neue Funktionen enthält die Version nicht. Das Format der Crawl-Dateien und Ihre Einstellungen bleiben, wie sie sind.

- Anfragen an KI-Anbieter und Weiterleitungen: Antwortete der Server eines KI-Anbieters mit einer Weiterleitung, folgte OpenSpider ihr. Der Inhalt der Anfrage und bei manchen Anbietern auch der API-Schlüssel hätten so einen anderen Server erreichen können. Uns ist kein Fall bekannt, in dem das missbraucht wurde. OpenSpider folgt bei KI-Anbietern jetzt keiner Weiterleitung mehr; eine solche Antwort erscheint als Fehler mit dem Statuscode und wird nicht wiederholt. Wenn Sie Ollama hinter einer Adresse nutzen, die umleitet, zum Beispiel von http auf https, tragen Sie unter Einstellungen → KI → Konten → Ollama bei „Server-URL“ die Adresse ein, auf die sie umleitet.
- Schutz von Crawls, die über MCP gestartet werden: Diese Crawls rufen private und lokale Adressen nur ab, wenn Sie es erlauben. Die Prüfung erkannte eine private Adresse in bestimmten IPv6-Adressen nicht (IPv4-kompatibel, NAT64, 6to4) und ließ einige reservierte Bereiche aus, etwa 192.0.0.0/24. Diese Adressen sind jetzt ebenfalls gesperrt. Crawls, die Sie in der App oder auf der Kommandozeile starten, sind nicht betroffen.
- JavaScript-Rendering von Seiten auf localhost und im lokalen Netz: Aktuelle Versionen des Browsers luden für solche Seiten keine Skripte, Stylesheets und anderen Dateien, und das ohne Meldung. Die gerenderte Seite konnte deshalb unvollständig sein. Diese Dateien werden jetzt geladen. Dafür ruft der Browser die Seite selbst noch einmal ab; Ihr Server sieht also je gerenderter Seite eine zusätzliche Anfrage. Seiten auf öffentlichen Adressen werden wie bisher gerendert und erreichen über den Browser weiterhin keine Adressen in Ihrem Netz. Haben Sie einen Proxy manuell eingetragen oder wurde der Crawl über MCP gestartet, arbeitet das Rendering ebenfalls wie bisher.
- „Gleichzeitige Anfragen“ je KI-Anbieter: Im Reiter „Erweitert“ der KI-Einstellungen ließ sich der Wert nur für Ollama speichern. Für Anthropic, OpenAI und OpenRouter ging er ohne Meldung verloren. Er wird jetzt für jeden Anbieter gespeichert, und wenn das Speichern scheitert, steht das am Feld. Außerdem begrenzte der Wert für OpenAI jeden KI-Lauf, egal welcher Anbieter verwendet wurde. Jetzt gilt der Wert des Anbieters, an den der Lauf seine Anfragen sendet.
- Kosten von KI-Antworten ohne Verbrauchsangabe: Meldete ein Anbieter nicht, wie viele Tokens eine Antwort verbraucht hat, stand die Anfrage mit Kosten 0 im KI-Protokoll, und das Budget zählte sie nicht mit. OpenSpider verwendet in diesem Fall jetzt die eigene Schätzung und kennzeichnet sie als Schätzung. Meldet der Anbieter die Kosten, aber keine Tokenzahlen, gelten die gemeldeten Kosten. Vorhandene Protokolleinträge ändern sich nicht.
- KI-Lauf stoppen oder seinen Crawl pausieren: Hatte ein Anbieter OpenSpider zum Warten aufgefordert, etwa nach zu vielen Anfragen, endete der Lauf erst nach dieser Wartezeit, und es konnte noch eine weitere Anfrage hinausgehen. Die Wartezeit endet jetzt sofort, und es geht keine Wiederholung mehr hinaus. Anfragen, die schon unterwegs sind, werden zu Ende geführt. Seiten, die gewartet haben, bleiben offen und werden erneut angefragt, wenn Sie den Crawl fortsetzen oder den KI-Lauf neu starten.
- Crawls, die auf einen Unterordner beschränkt sind: Von Links, die aus dem Startordner hinausführen, wird nur der Statuscode geprüft. Nach Pausieren und Fortsetzen, nach „Neu crawlen“ und in Crawls mit sehr langer Warteschlange wertete OpenSpider diese Seiten wie Seiten des Ordners aus und rief auch ihre Links ab. Der Crawl konnte deshalb weit über den Ordner hinausgehen. Solche Seiten werden jetzt auch in diesen Fällen nur geprüft. Das gilt auch, wenn Sie einen Crawl fortsetzen, der mit einer früheren Version pausiert wurde. Seiten, die schon versehentlich gecrawlt wurden, bleiben in der Datei; ein neuer Crawl liefert ein sauberes Ergebnis.

## [1.1.1] - 2026-12-10

OpenSpider 1.1.1 fixes problems reported right after 1.1.0: outdated numbers during a running crawl, the notice when a server throttles the crawl, several points in the sidebar and the table, the page type of homepages, the message after an export and the review panel of the AI suggestions. Crawling, analysis and exports otherwise work as in 1.1.0.

- Numbers during a running crawl: since 1.1.0, the count behind "Overview", "Issues" and the filter counts of the sidebar took longer with every crawled page while a crawl was running or paused. In a test file with 1,500 crawled pages and 450,000 links, one of its queries took about 45 seconds; it now takes 0.2 seconds. Because OpenSpider pauses between two counts for three times the duration of the last one, the numbers could be several minutes old, and new status codes appeared late. The same query slowed down AI runs and the cost estimate on a paused crawl; that is fixed as well. If a count takes longer than 10 seconds, OpenSpider now writes a warning to the log.
- Notice when a server throttles the crawl: when a server rejected requests (status code 429 or 503), OpenSpider slowed down as intended, but showed the dialog "Crawl notice" with the internal code "network-throttled" and no explanation. The dialog is gone. While at least one host is throttled, the status bar shows "Throttled"; its tooltip names the hosts and explains what happens. The note disappears when the host is served normally again. How fast OpenSpider speeds up again after throttling is unchanged in this version.
- Click on a tab group after "Overview": if you had clicked a filter in the sidebar, opened "Overview" and then chose a tab group such as "URLs", the table jumped back to the filter of the earlier click. A click in the sidebar now takes effect exactly once. With "Overview" open, a click on a row of the sidebar switches to the tabs at once.
- Filter bar: after a tab change, the count of the active filter arrived a moment later and pushed the following elements to the right. The active filter now shows the count from the sidebar until the table has its own.
- Overview in the sidebar: a click anywhere in a row, also on the number or the percentage, sets tab and filter like a click on the name. "Total Internal URLs" and "Total External URLs" lead to the tabs "Internal" and "External". Type and priority of an issue appear only when the filter has found at least one URL.
- Crawl configuration: the dialog has a "Close" button at the right of its header. It works like "Cancel".
- Security: the library OpenSpider uses to send e-mails is updated to lettre 0.11.26, which fixes five security advisories (RUSTSEC-2026-0665 to RUSTSEC-2026-0669).
- AI Page Type: a homepage that mainly lists products, categories or posts was classified as "category". The question "AI Page Type" now treats the entry page of a website as "homepage", including the entry page of a language or country version such as "/en/". The question has version 1.1.0. Existing crawls keep their answers and show the note "Question updated (1.0.0 → 1.1.0) – analyse again?"; only "Analyse again" sends new requests.
- Message after an export: with a long file path, "Open folder" was cut off and the "Close" button lay outside the window. The path now wraps, and both buttons stay inside the message. This also applies to other messages of this kind.
- Message after an export closes itself: a message about a successful export without warnings disappears after 10 seconds. It stays as long as the pointer rests on it or the keyboard focus is in it. Messages about errors, cancelled exports, warnings or skipped exports stay until you close them.
- Review panel in the "AI Suggestions" tab: "Collapse" only hid the content, and the panel kept almost its full width. Collapsed, it is now a narrow strip with the "Expand" button, and the table gets the width. OpenSpider remembers the state after a restart. For selected URLs, "AI → Generate suggestions for selected URLs…" stays available in the context menu of the table.

### Deutsch

OpenSpider 1.1.1 behebt Probleme, die direkt nach 1.1.0 gemeldet wurden: veraltete Zahlen im laufenden Crawl, die Meldung, wenn ein Server den Crawl bremst, mehrere Punkte in Seitenleiste und Tabelle, den Seitentyp von Startseiten, die Meldung nach einem Export und den Prüfbereich der KI-Vorschläge. Crawlen, Analyse und Exporte arbeiten sonst wie in 1.1.0.

- Zahlen im laufenden Crawl: Seit 1.1.0 dauerte die Zählung hinter „Übersicht“, „Befunde“ und den Filterzahlen der Seitenleiste mit jeder gecrawlten Seite länger, solange ein Crawl lief oder pausiert war. In einer Testdatei mit 1.500 gecrawlten Seiten und 450.000 Links brauchte eine ihrer Abfragen rund 45 Sekunden; jetzt sind es 0,2 Sekunden. Weil OpenSpider zwischen zwei Zählungen das Dreifache der letzten Dauer wartet, konnten die Zahlen mehrere Minuten alt sein, und neue Statuscodes erschienen spät. Dieselbe Abfrage bremste KI-Läufe und die Kostenschätzung auf einem pausierten Crawl; auch das ist behoben. Dauert eine Zählung länger als 10 Sekunden, schreibt OpenSpider jetzt eine Warnung ins Protokoll.
- Meldung, wenn ein Server den Crawl bremst: Wies ein Server Anfragen ab (Statuscode 429 oder 503), wurde OpenSpider wie vorgesehen langsamer, zeigte aber den Dialog „Crawl-Meldung“ mit dem internen Kürzel „network-throttled“ und ohne Erklärung. Den Dialog gibt es nicht mehr. Solange mindestens ein Host gedrosselt ist, zeigt die Statusleiste „Gedrosselt“; der Tooltip nennt die Hosts und erklärt, was geschieht. Der Hinweis verschwindet, sobald der Host wieder normal bedient wird. Wie schnell OpenSpider nach einer Drosselung wieder Tempo aufnimmt, ist in dieser Version unverändert.
- Klick auf eine Tab-Gruppe nach der „Übersicht“: Wer in der Seitenleiste einen Filter angeklickt, die „Übersicht“ geöffnet und dann eine Tab-Gruppe wie „URLs“ gewählt hatte, landete wieder beim Filter des früheren Klicks. Ein Klick in der Seitenleiste wirkt jetzt genau einmal. Ist die „Übersicht“ offen, wechselt ein Klick auf eine Zeile der Seitenleiste sofort in die Tabs.
- Filterleiste: Nach einem Tab-Wechsel traf die Anzahl des aktiven Filters einen Moment später ein und schob die folgenden Elemente nach rechts. Der aktive Filter zeigt jetzt die Anzahl aus der Seitenleiste, bis die Tabelle ihre eigene hat.
- Übersicht in der Seitenleiste: Ein Klick irgendwo in der Zeile, auch auf die Zahl oder den Anteil, setzt Tab und Filter wie ein Klick auf den Namen. „Interne URLs insgesamt“ und „Externe URLs insgesamt“ führen zu den Tabs „Intern“ und „Extern“. Typ und Priorität eines Befunds stehen nur noch da, wenn der Filter mindestens eine URL gefunden hat.
- Crawl-Konfiguration: Der Dialog hat rechts in der Kopfzeile eine Schaltfläche „Schließen“. Sie wirkt wie „Abbrechen“.
- Sicherheit: Die Bibliothek, mit der OpenSpider E-Mails versendet, ist auf lettre 0.11.26 aktualisiert; das behebt fünf Sicherheitshinweise (RUSTSEC-2026-0665 bis RUSTSEC-2026-0669).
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
