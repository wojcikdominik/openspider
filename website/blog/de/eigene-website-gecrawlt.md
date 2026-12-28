---
title: Wir haben unsere eigene Website gecrawlt
description: OpenSpider meldet zu lange Descriptions. Auf openspider.de hatten wir vier davon, zwei kamen nach der ersten Meldung dazu.
date: 2026-12-28
slug: eigene-website-gecrawlt
---

Am 9. Dezember hat OpenSpider auf openspider.de zwei Meta Descriptions gefunden, die zu lang waren: die der deutschen und die der englischen Startseite. Geändert haben wir an beiden nichts. Stattdessen kam das KI-Handbuch auf die Website, auf Deutsch und auf Englisch, und jede der neuen Seiten brachte wieder eine zu lange Description mit.

Am 28. Dezember haben wir noch einmal gecrawlt. Aus zwei Treffern waren vier geworden.

So sieht das als Abfrage an die Crawl-Datei aus:

```sql
SELECT replace(address, 'https://openspider.de', '') AS seite,
       length(meta_description_1) AS zeichen
FROM q_urls
WHERE length(meta_description_1) > 155
ORDER BY zeichen DESC;
```

| seite | zeichen |
|---|---|
| /handbuch/ki/ | 182 |
| / | 177 |
| /en/ | 165 |
| /en/manual/ki/ | 160 |

Wir schreiben also ein Programm, das zu lange Descriptions meldet, lassen es über unsere Website laufen und veröffentlichen danach zwei neue. Die längste steht ausgerechnet auf der Seite, die eine Funktion erklärt, mit der du dir passende Descriptions vorschlagen lassen kannst.

## Was der Crawl gesehen hat

44 Adressen. 27 gehören uns, davon sind 20 HTML-Seiten. Die übrigen 17 führen zu GitHub, die meisten zu einzelnen Versionen aus unserem Changelog. Unsere 27 haben alle mit Status 200 geantwortet, und jede HTML-Seite zeigt mit ihrem Canonical auf sich selbst.

Das ist eine kleine Website, und kaputt ist an ihr nichts. Übrig bleibt Kleinkram, bei dem jemand entscheiden muss.

## Was wir ändern

Die Description der Startseite ist neu. Vorher zählte sie auf, was OpenSpider alles verbindet, und war damit nach 177 Zeichen fertig. In der Ergebnisvorschau brach sie mitten im letzten Satz ab. Jetzt steht dort in 144 Zeichen, was das Programm tut, was es kostet und worauf es läuft.

Die anderen drei kürzen wir ebenfalls. Beim KI-Handbuch ist die Ursache leicht zu finden: Die Description ist das Inhaltsverzeichnis der Seite, mit Kommas dazwischen. So etwas schreibt man, wenn das Feld als letztes dran ist.

Dann die Header. Keine unserer 27 Antworten hat eine `Content-Security-Policy` oder ein `X-Frame-Options`. Der erste Header sagt dem Browser, aus welchen Quellen eine Seite Skripte und andere Inhalte laden darf. Der zweite regelt, ob fremde Seiten sie in einen Rahmen einbetten dürfen. OpenSpider stuft beides als Warnung mit niedriger Priorität ein. Für eine Website ohne Login passt das. Den ersten Header rüsten wir trotzdem nach, und seine Regel `frame-ancestors` erledigt das Thema Rahmen gleich mit.

## Was wir so lassen

Neun Titles sind kürzer als 30 Zeichen. Einer davon lautet „Impressum | OpenSpider“ und hat 22. Wir könnten ihn auf „Impressum und Anbieterkennzeichnung“ strecken, dann wäre der Filter leer und niemandem geholfen. Wer ein Impressum sucht, sucht das Wort Impressum.

Die Download-Seite hat auf Deutsch und Englisch denselben Title:

```sql
SELECT lower(title_1) AS title, count(*) AS seiten
FROM q_urls
WHERE title_1 IS NOT NULL
GROUP BY lower(title_1)
HAVING count(*) > 1;
```

| title | seiten |
|---|---|
| download & installation \| openspider | 2 |

Genau genommen unterscheiden sie sich im großen und kleinen I. OpenSpider sieht darüber hinweg, und das ist richtig so, denn in einer Ergebnisliste fällt dieser Unterschied keinem Menschen auf. Die beiden Seiten verweisen aber per hreflang aufeinander, und „Download & Installation“ heißt nun einmal in beiden Sprachen so. Ein doppelter Title ist dann ein Problem, wenn zwei Seiten um dieselbe Suche streiten. Diese hier teilen sich die Arbeit.

Eine einzige Adresse im Crawl leitet weiter: der Link auf die neueste Version bei GitHub, mit Status 302. Normalerweise würden wir raten, gleich das Ziel zu verlinken. Hier wäre das falsch. Der Link soll ja immer dorthin führen, wo gerade die neueste Version liegt, und zur Zeit des Crawls war das 1.1.3. Hätten wir das Ziel fest eingetragen, wäre der Link beim nächsten Release veraltet.

Und ein Beinahe-Treffer: Unser englisches Impressum hat 204 Wörter. Unter 200 meldet OpenSpider eine Seite als inhaltsarm. Ein gestrichener Nebensatz im Haftungsausschluss, und wir hätten offiziell zu wenig Content auf der Seite, die niemand freiwillig liest.

## Warum aus zwei vier wurden

Der erste Crawl nannte zwei Adressen, und zwei Adressen sehen aus wie eine kleine Aufgabe für irgendwann. Dass uns der Fehler beim Veröffentlichen durchrutscht, stand dort nicht. Das zeigte erst der zweite Crawl: 18 HTML-Seiten am 9. Dezember, 20 am 28. Dezember, und auf beiden zusätzlichen war die Description zu lang geraten.

Ein zweiter Crawl lohnt sich deshalb vor allem wegen der Treffer an neuen Seiten. Eine alte Seite mit einer zu langen Description musst du einmal reparieren. Zwei neue mit demselben Fehler heißen, dass die dritte ihn auch haben wird, solange niemand vor dem Veröffentlichen nachsieht. OpenSpider kann [zwei Crawls vergleichen](/handbuch/#deployment) und zeigt dir, was seit dem letzten dazugekommen ist. Die Funktion gab es am 9. Dezember schon.
