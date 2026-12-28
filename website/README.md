# OpenSpider Projektwebsite · M3-W01

`site/` enthält die direkt auslieferbare Website: Deutsch unter `/`, Englisch unter
`/en/`, jeweils Funktionen, Download/Installation, FAQ, Impressum und Datenschutz und
404-Seite. Gemeinsames CSS, Bilder und Icons liegen unter `site/assets/`.
Keine Laufzeitabhängigkeiten. Browser-JavaScript gibt es nur ergänzend: `assets/beta-feedback.js`
(Versionsvorbelegung im Beta-Formular), `assets/netz.js` (Szene der Startseite), `assets/faden.js` (Spinne am Faden),
`assets/inhalt.js` (Leseposition im Inhaltsverzeichnis) und
`assets/zeitachse.js` (Beispieldaten auf `/enterprise/`); alle Seiten funktionieren ohne.
Das Formular sendet an `POST /api/feedback`, siehe `api/README.md` (PHP, nicht Teil von `site/`).
Die Danke-Seiten `/beta/danke/` und `/en/beta/thanks/` sind `noindex` und stehen nicht in der Sitemap.
Das bestehende Verzeichnis `placeholder/` bleibt unverändert.

## Auslieferung (erst nach Nutzer-Go, D12)

Dieses Paket veröffentlicht nichts und ändert weder DNS noch Hosting. Die folgenden
Schritte sind ausschließlich eine Anleitung für die spätere Veröffentlichung nach
ausdrücklichem Go des Nutzers. Echte Download-Links ergänzt M3-W02 für Version 1.0
oder eine öffentliche Beta.

Den **Inhalt** von `website/site/` einschließlich Unterordnern nach
`/var/www/openspider.de/public/` kopieren, zum Beispiel vom Repository-Verzeichnis:

```sh
cp -R website/site/. /var/www/openspider.de/public/
```

Caddy muss dieses Verzeichnis als Root mit `file_server` ausliefern.
Canonical-URLs setzen HTTPS und die Domain `openspider.de` voraus.
Die Verzeichnis-URLs verwenden abschließende Schrägstriche. Für unbekannte URLs
muss Caddy die mitgelieferte `/404.html` beziehungsweise `/en/404.html` als
Fehlerdokument mit HTTP-Status 404 ausliefern; `file_server` wählt diese Dateien
nicht automatisch aus. Diese Serverkonfiguration ist beim Betreiber vorzunehmen.
Lokale Vorschau: `python3 -m http.server 8000 --directory website/site`.

## Inhalt und Quellen

Ausschließlich Repo-Inhalte: `README.md`, `docs/ARCHITECTURE.md`, `docs/spec/*`
und die Paketvorgaben aus `docs/plan/M3.md` / `M3-packages.json` (M3-W01). Crawl und Analyse-Tabs: Spec 01–03 und 05;
Exporte, Vergleich und Aufgabenplanung: Spec 06 (OUT-001 ff., OUT-140 ff.,
OUT-200 ff.); Change Detection: Spec 03 (TECH-300 ff.); MCP: Spec 10
(AGENT-001 ff.). Plattformen und Voraussetzungen: Architektur sowie Spec 06,
OUT-260–267 und OUT-273. Linux wird ausdrücklich auf Kern/CLI beschränkt;
Eine Linux-Desktop-App ist eine bewusste Lücke (OUT-264); Linux-CLI nach OUT-273
bleibt vorgesehen. Die Download-Seiten nennen die Mindestplattformen, einschließlich Windows on ARM
unter x64-Emulation, und die aktuelle stabile Version. Keine Leistungszahlen oder künftigen
Veröffentlichungstermine. Alle Seiten beschreiben die aktuelle stabile Version; Funktionen, die erst mit
der nächsten Version kommen, stehen dort noch nicht.

## Gestaltung, gemeinsame Teile und Crawl-Szene

Alle Seiten nutzen `assets/openspider.css`, alle außer den Startseiten, Teams und Enterprise dazu `assets/seiten.css`. Alle Seiten gibt es auf Deutsch und Englisch. Kopf und Fuß der Seiten stehen nur in `website/teile/`. Die Szene auf der Startseite zeigt einen echten Crawl von openspider.de aus
`website/demo/openspider-de.json`.

```sh
python3 website/build-demo.py <crawl.ospider>    # nur bei einem neuen Crawl; braucht gespeicherten Quelltext und zstd
python3 website/build-bilder.py <ordner>         # nur bei neuen App-Aufnahmen; braucht cwebp
python3 website/build-blog.py                    # Blog, RSS und Sitemap-Einträge aus website/blog/{de,en}/*.md
python3 website/build-seiten.py                  # zuletzt: setzt Teile, Faden, Bilder und Daten zwischen <!-- bau:… --> ein
```

`build-seiten.py` erzeugt auch `assets/netz.css` (Lage und Zeiten der Knoten). Die Kontaktadresse auf `/teams/` und `/enterprise/`
steht nur in `website/teile/kontakt.txt`. Nach einem neuen Crawl die Winkel in `build-seiten.py` ergänzen und die Zahlen im
Fließtext der Startseite prüfen (Befunde, Dauer, Aufruf des Agenten); sie stehen dort von Hand.

### Regeln für jede Seite

- **Faden:** Eine Linie führt von der ersten Sache auf der Seite (Netz, Dateistapel, Säule) bis zur Spinne am Ende, ohne Lücke. Neben dem
  Text hängt sie an `.am-faden` (links) oder `.am-faden rechts`, dazwischen zeichnet `<!-- bau:bogen-l-r -->` den Übergang. Schmal
  läuft sie immer links. Nachschlageseiten (Handbuch, Rechtstexte, Artikel) kommen ohne Faden durch den Text aus.
- **Spinne:** Es gibt je Seite eine. Sie steht im HTML am Ende (`.abseilen`), `faden.js` lässt sie beim Scrollen mitlaufen. Nicht als
  Schmuck neben Überschriften, Listen oder Knöpfe setzen. Abstand zum Text: 16 px am Handy, 40 px über Überschriften.
- **Raster:** Text beginnt am linken Seitenrand (`--rand`) und endet nach 34 em. Tabellen, Bilder und große Sätze nutzen die volle Breite.
  „Überschrift links, Absatz rechts“ höchstens einmal je Seite, keine Karten, keine Raster aus gleichen Kästen.
- **Überschriften:** Sie sagen etwas über den Inhalt, in einem Satz. Zwei kurze Schläge („Kostet nichts. Gehört dir.“) gibt es nur
  einmal, am Schluss der Startseite. Keine Zeilchen in Versalien darüber, keine Nummern davor.
- **Bilder:** Jede Seite, die etwas über die App sagt, zeigt die App: echte Aufnahmen mit openspider.de, nur beschnitten, so groß, dass
  die Schrift bei 1440 px mindestens 12 px hoch wirkt, mit Datum des Crawls in der Unterschrift. 1 px Rand `#2c4267`, Radius 10 px, kein
  Geräterahmen, eigener Hochkant-Ausschnitt fürs Handy. Eine Seite, die nur aus Text und Tabellen besteht, ist noch nicht fertig.
- **Seitenformen:** Nachschlagen (`.nachschlagen` mit `.inhalt` und `.prosa`) für Handbuch, Fragen und Artikel; Versionen als Knoten am
  Faden (`.versionen`); zwei große Zeilen als Knöpfe (`.holen`) für den Download; `.allein` für 404 und Danke.
- **Tabellen:** Nur für Daten, die man vergleicht, und mit echten Werten. Beispieldaten stehen als „Beispieldaten“ dabei.
- **Technik:** Keine `style`-Attribute, keine `<style>`-Blöcke, keine Inline-Skripte, nichts von fremden Servern. Ohne JavaScript und mit
  reduzierter Bewegung ist alles lesbar. `check-site.mjs` prüft das, dazu Descriptions mit höchstens 155 Zeichen.

### Blogartikel

Eine Datei je Artikel unter `website/blog/de/`, Kopf mit `title`, `description` (höchstens 155 Zeichen), `date` und `slug`. Welches
Markdown geht, steht in `build-blog.py`; Unbekanntes bricht den Bau ab. Die Adresse ist `/blog/<slug>/` und bleibt danach, wie sie ist.

Der Text eines Artikels liegt je Sprache in einer Datei, englisch unter `website/blog/en/` mit `de: <slug des deutschen Artikels>` im Kopf. Fehlt
das Gegenstück, bricht der Bau ab. Feeds: `/blog/feed.xml` und `/en/blog/feed.xml`.

### Schrift

Inter 4.1 (variabel, 400 bis 700) liegt als `site/assets/schrift/inter-4.1.woff2` bei uns, verkleinert auf die benutzten Zeichen; Lizenz
(SIL OFL 1.1) daneben und in `NOTICE`. Braucht ein neuer Text ein weiteres Zeichen, `build-schrift.py` mit der `InterVariable.ttf` aus dem
Release von `rsms/inter` laufen lassen (Python-Pakete `fonttools` und `brotli`); es meldet fehlende Zeichen und die Maße der Ersatzschrift.
Alle Seiten laden die Schrift vor. Ändert sich die Datei, bekommt sie einen neuen Namen.

## Sicherheits-Header

Der Webserver liefert alle Seiten mit genau diesem Header aus. Die ganze Website ist damit geprüft (Chromium und WebKit, 28.12.2026):

```text
Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'
```

Seit dem 28.12.2026 auf dem Server gesetzt. Die Zeile steht dort zweimal, auch in `handle_errors 404`, sonst fehlt sie den 404-Seiten. `frame-ancestors 'none'` ersetzt `X-Frame-Options`. Kommt eine neue Art von Inhalt dazu (etwa Video), erst hier ergänzen und prüfen.

## Neue Version eintragen

Die aktuelle Version steht nur an einer Stelle: `website/changelog/releases.json`. Bei einem stabilen Release:

1. Neuen Eintrag mit Version und Datum oben in `releases.json` ergänzen, sobald die Version veröffentlicht ist
   (die Notes `docs/release/notes/<Version>.md` müssen vorliegen).
2. `python3 website/build-changelog.py` ausführen. Das Skript erzeugt die Changelog-Seiten und setzt auf allen
   anderen Seiten Version und Datum ein.
3. Prüfungen ausführen (Abschnitt Prüfung) und `releases.json` samt allen geänderten Seiten committen.

Soll eine Seite die aktuelle Version nennen, dann nur so, nie als fester Text; das Datum ist optional:

```html
<span data-release="version">1.1.4</span>
<time data-release="date" datetime="2026-12-28">28. Dezember 2026</time>
```

Als aktuell gilt die höchste Version ohne Zusatz wie `-beta.1`; Betas ändern die Angabe nicht.
`check-site.mjs` schlägt fehl, wenn eine Seite eine andere Version als aktuell nennt, zum Beispiel
„aktuelle Version 1.0“ oder „OpenSpider 1.0 ist da“. Neue Funktionen beschreibst du wie bisher von Hand.

## Changelog-Seiten

`/neuigkeiten/` und `/en/changelog/` werden erzeugt, nicht von Hand gepflegt:
`python3 website/build-changelog.py` liest `docs/release/notes/<Version>.md` (dieselbe Quelle wie
Update-Dialog und GitHub-Release) und `website/changelog/releases.json` (veröffentlichte Versionen
mit Datum, neueste zuerst). Notes, die nur deutsch vorliegen, brauchen
`website/changelog/en/<Version>.md`.

## Prüfung

```sh
python3 website/build-changelog.py --check
python3 website/build-seiten.py --check
node website/check-site.mjs
bash scripts/check-neutral.sh
```

Der Node-Check benötigt keine Abhängigkeiten. Er prüft alle HTML-Seiten,
interne Links einschließlich Sprungmarken, Assets, erlaubte externe Links,
eindeutige Titel/Beschreibungen, Canonicals, gegenseitige hreflang-Paare,
Sprachwechsel, Überschriften, alt-Attribute, Social-Metadaten, JSON-LD,
Sitemap (ohne noindex-Seiten), robots.txt, OG-Bildmaße, das Formularziel `/api/feedback`,
die erlaubten Skripte, die als aktuell genannte Version und das Gewicht beider Startseiten.
Unkomprimiert einschließlich CSS, Logo, Bildern und aller referenzierten Icons muss jede Startseite
unter 200.000 Byte bleiben; das Skript gibt die Werte aus.
Das nur in Metadaten referenzierte OG-Bild wird beim Seitenaufruf nicht geladen.
Im ursprünglichen Website-Lauf wurde der Check zusätzlich mit absichtlich beschädigten Links, Bildern,
alt-Attributen, hreflang und h1 geprüft; alle Fehler wurden erkannt.

Im ursprünglichen Website-Lauf zusätzlich lokal in Chrome geprüft: alle 14 Seiten bei 320 und 1280 px,
jeweils hell/dunkel (56 Kombinationen). Kein horizontaler Überlauf, keine
fehlenden Bilder, geprüfte Textkontraste auf WCAG-AA-Niveau, Skip-Link bei
Fokus sichtbar. Die beiden Startseiten und das OG-Bild wurden visuell gesichtet.
Am 31.10.2026 erneut mit Chromium geprüft: alle 56 Kombinationen ohne
horizontalen Überlauf, fehlende Bilder, HTTP- oder JavaScript-Fehler. Lange
Überschriften umbrechen jetzt auch bei 320 px.
Dies ersetzt keine vollständige manuelle Prüfung mit Screenreader.

## Offene Punkte vor Veröffentlichung

- Impressum und Datenschutzerklärung sind aus evnxt.de/wojcik.de übernommen und an openspider.de angepasst
  (keine Cookies, kein Tracking, Zugriffsprotokolle bis neun Wochen, Hoster Hetzner). Brand-Dateien sind eingesetzt;
  das OG-Bild ist aus dem neuen Logo erzeugt.
- Caddy-Fehlerseiten wie oben anbinden und HTTPS/404 nach dem Kopieren prüfen.
