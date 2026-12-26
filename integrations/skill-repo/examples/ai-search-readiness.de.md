# KI-Suche: openspider.de, Crawl vom 09.12.2026

**Kurz:** Ja. Im Crawl sind alle 18 HTML-Seiten erreichbar (Status 200), indexierbar und für alle Bots freigegeben. Titel, H1 und Fließtext stehen bereits im ausgelieferten HTML. Ein echtes Hindernis zeigt der Crawl nicht. Offen sind vor allem drei Punkte, die dieser Crawl nicht gemessen hat: strukturierte Daten, die Sitemap und die llms.txt-Prüfung.

**Grundlage:** gespeicherter Crawl `01a25a0f-3d2e-7b84-883e-f3098e2a002a` (Start-URL https://openspider.de/, Status Completed, 09.12.2026 ab 10:07 Uhr, Dauer 2 Sekunden, OpenSpider 1.1.0). Gefunden wurden 44 URLs, gecrawlt 36, davon 25 intern (18 HTML, 5 Bilder, 1 CSS, 1 JavaScript) und 11 extern. Die Warteschlange ist leer. JavaScript-Rendering, Extraktion strukturierter Daten und HTML-Speicherung waren aus. Die Prüfung zeigt, ob KI-Crawler die Seiten erreichen und lesen können, nicht ob eine KI die Seite zitiert oder nennt.

## Zugang

Keine Probleme gefunden.

- **Statuscodes:** 25 von 25 internen URLs liefern 2xx. Es gibt 0 interne 4xx, 0 interne 5xx, 0 interne Weiterleitungen und 0 Weiterleitungsketten.
- **robots.txt:** Die Datei https://openspider.de/robots.txt wurde mit Status 200 gelesen. Sie enthält nur eine Gruppe `User-agent: *` mit `Allow: /` und den Verweis `Sitemap: https://openspider.de/sitemap.xml`. Es gibt keine eigene Gruppe für KI-Bots wie GPTBot, OAI-SearchBot, ClaudeBot, PerplexityBot oder Google-Extended. Damit dürfen Such-Bots, Trainings-Bots und Abrufe für Nutzer gleichermaßen alles lesen. Dazu passt, dass die Spalten AI Search Bots Blocked, AI Training Bots Blocked und AI User Fetchers Blocked bei allen 18 HTML-Seiten leer sind. Intern sind 0 URLs durch robots.txt gesperrt.
- **Direktiven:** Alle 18 HTML-Seiten sind „Indexable“. Noindex, NoSnippet, Max-Snippet und NoArchive kommen jeweils 0-mal vor. Jede Seite hat einen Canonical auf sich selbst (18 von 18).
- **Erreichbarkeit über Links:** Die größte Klicktiefe ist 2, die Startseite liegt auf Tiefe 0, 9 Seiten auf Tiefe 1 und 8 auf Tiefe 2. Pages With High Crawl Depth: 0. Jede Seite hat mindestens 11 interne Links, die auf sie zeigen, das Handbuch (DE und EN) sogar je 55.

## Lesbarkeit

- **Inhalt im HTML:** Ohne Rendering wurden Titel, H1 und Wortzahl aus dem rohen HTML gelesen. Alle 18 Seiten haben einen Titel und eine H1 (Missing: jeweils 0). Die Wortzahlen sind plausibel: von 204 (https://openspider.de/en/legal/) bis 3.619 (https://openspider.de/en/manual/), die Startseite hat 344. Low Content Pages: 0. Der Haupttext wird also auf dem Server erzeugt. Ob Teile erst per JavaScript nachladen, ist nicht gemessen (siehe unten).
- **Kurze Titel, 7 Seiten (Priorität Mittel):** Die Titel sind kürzer als 30 Zeichen, zum Beispiel https://openspider.de/faq/ („Häufige Fragen | OpenSpider“), https://openspider.de/handbuch/ („Benutzerhandbuch | OpenSpider“) und https://openspider.de/en/manual/ („User guide | OpenSpider“). Für KI-Systeme ist das ein schwaches Signal, denn der Titel beschreibt die Seite trotzdem richtig. Laut KI-Prüfung passt der Titel bei 18 von 18 Seiten zum Inhalt („AI Title Matches Content: True“). **Verbesserung:** Bei FAQ und Handbuch den Gegenstand nennen, etwa „Häufige Fragen zum SEO-Crawler OpenSpider“. **Prüfen:** Im nächsten Crawl sollte der Filter Page Titles: Below 30 Characters bei diesen Seiten nicht mehr anschlagen.
- **Doppelter Titel und doppelte H1, 2 Seiten:** https://openspider.de/download/ („Download & Installation | OpenSpider“) und https://openspider.de/en/download/ („Download & installation | OpenSpider“). Die beiden Texte unterscheiden sich nur in der Groß- und Kleinschreibung, und die Seiten sind die deutsche und die englische Fassung derselben Seite. Hreflang ist auf allen 18 Seiten gesetzt, Fehler darin: 0. Ich sehe keinen Handlungsbedarf. Wer den Treffer loswerden will, kann den deutschen Titel eindeutig deutsch formulieren.
- **Lesbarkeit „schwierig“, 5 Seiten:** Der Filter rechnet mit der englischen Flesch-Formel, die Seiten sind aber deutsch. Das ist höchstens ein grober Hinweis und kein Befund.
- **Meta-Beschreibung über 155 Zeichen, 2 Seiten:** https://openspider.de/ und https://openspider.de/en/. Für das Verständnis durch eine KI ist das ohne Bedeutung.

## Struktur

- **Interne Ankertexte:** Bei 2 Seiten (https://openspider.de/faq/ und https://openspider.de/en/faq/) meldet der Crawl einen allgemeinen Ankertext. Unter den Links der deutschen FAQ ist „Details“ der einzige allgemeine Text, er zeigt auf https://openspider.de/handbuch/. Dass genau dieser Link den Treffer auslöst, ist meine Lesart, das Tool nennt den Anker nicht. Die englische FAQ habe ich nicht im Einzelnen geprüft. **Verbesserung:** Das Ziel im Ankertext nennen, zum Beispiel „Details im Handbuch“. Geringe Priorität.
- **Strukturierte Daten:** nicht gemessen (siehe unten).
- **llms.txt:** nicht bestätigt (siehe unten).

## Seitenprüfung

Der Crawl hat kein HTML gespeichert (`url_content`: „not_stored“). Die folgende Einschätzung beruht deshalb nur auf Titel, H1, Meta-Beschreibung, erster H2 und Wortzahl. Sie ist meine Bewertung und keine Messung.

- **https://openspider.de/** (344 Wörter): Die H1 „Der Crawler für die Agentic Ära.“ allein sagt noch nicht, worum es geht. Die Meta-Beschreibung erklärt es dagegen deutlich: technische SEO-Probleme finden, Crawling und Analyse, Daten auf dem eigenen Rechner. Ob dieser Satz auch im sichtbaren Text oben auf der Seite steht, lässt sich ohne gespeichertes HTML nicht prüfen.
- **https://openspider.de/funktionen/** (716 Wörter): Titel, H1 („Funktionen für technische SEO“) und Beschreibung nennen Angebot und Zielgruppe eindeutig. Die KI-Prüfung stuft die Seite als „product“ ein (0,99).
- **https://openspider.de/download/** (682 Wörter): Klar beschrieben: Downloads für macOS und Windows, Systemvoraussetzungen, Prüfsummen. Die KI-Prüfung ordnet die Seite als „media“ ein (0,95), nicht als Produkt- oder Download-Seite. Das ist nur ein Hinweis und keine Tatsache.
- **https://openspider.de/faq/** (640 Wörter): Die erste H2 ist als Frage formuliert („Ist OpenSpider Open Source?“). Wenn die übrigen Zwischenüberschriften ebenso aufgebaut sind, eignet sich die Seite gut für Antworten in der KI-Suche. Gemessen ist nur die erste H2. Die Meta-Beschreibung spricht noch von „der kommenden öffentlichen Beta“. Prüfen, ob das noch stimmt.
- **https://openspider.de/neuigkeiten/** (1.905 Wörter): Die erste H2 lautet „1.0.0“. Falls die Seite neuere Versionen weiter oben führen soll („die neueste zuerst“, laut Meta-Beschreibung), zeigt dieser Crawl einen älteren Stand.

## Nicht gemessen

- **JavaScript-Inhalte:** Rendering war aus. Alle Filter im Tab JavaScript (zum Beispiel Contains JavaScript Content, H1 Only In Rendered HTML) sind ohne Daten.
- **Strukturierte Daten:** Die Extraktion war aus. Missing Structured Data, Parse Errors und Validation Errors sind ohne Daten.
- **Sitemap:** Die robots.txt verweist auf https://openspider.de/sitemap.xml, der Crawl hat aber keine Sitemap gelesen. Der Tab Sitemaps zeigt überall 0 ohne Prozentwerte. URLs Not In Sitemap, Orphan URLs und Non-Indexable URLs In Sitemap sind deshalb nicht bewertet.
- **llms.txt:** Alle vier Filter im Tab AI Search (Missing, Invalid, With Broken Links, Links To Non-Indexable) stehen auf 0. In OpenSpider 1.1 läuft diese Prüfung nur auf Knopfdruck. Viermal 0 kann also „Datei vorhanden und gültig“ oder „nie geprüft“ bedeuten. Das ist hier nicht bestätigt.
- **Seitentext:** Es wurde kein HTML gespeichert, daher gibt es keine Prüfung des Volltexts.
- **Verhalten gegenüber echten KI-Bots:** Der Crawl lief mit dem eigenen User-Agent. Die robots.txt sagt nur, was erlaubt ist. Ob Server, CDN oder Firewall KI-Bots anders behandeln, zeigt er nicht.

## Nächste Schritte

1. Im Tab KI-Suche der App die llms.txt-Prüfung starten. Dann zeigt sich, ob es die Datei gibt und ob sie auf erreichbare, indexierbare Seiten verweist.
2. Den nächsten Crawl mit JavaScript-Rendering, Extraktion strukturierter Daten, HTML-Speicherung und Sitemap-Auswertung (https://openspider.de/sitemap.xml) laufen lassen. Erst dann sind die offenen Punkte oben belegt.
3. Kurze Titel von FAQ, Handbuch und User guide aussagekräftiger machen und den Ankertext „Details“ in der FAQ ersetzen. Beides ist geringe bis mittlere Priorität.
4. Auf Wunsch einen zweiten Crawl mit dem User-Agent eines KI-Bots (Overrides `user_agent.http` und `user_agent.robots_token`, zum Beispiel GPTBot), um zu sehen, ob der Server diesen Bot genauso behandelt.
