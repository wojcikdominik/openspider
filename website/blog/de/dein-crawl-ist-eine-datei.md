---
title: Dein Crawl ist eine Datei
description: Ein Crawl von OpenSpider ist eine SQLite-Datei. Fünf Abfragen an unsere eigene Website, mit Ergebnis und Schönheitsfehlern.
date: 2026-12-28
slug: dein-crawl-ist-eine-datei
---

Die beiden Handbuchseiten über KI gehören zu den längsten Texten auf openspider.de. Verlinkt sind sie von je vier Seiten, weniger als jede andere Seite der Website. Viel Arbeit im Text, und kaum ein Weg führt hin.

Einen Filter „viel geschrieben, wenig verlinkt“ hat sich bei uns niemand ausgedacht. Gefunden haben wir es mit sieben Zeilen SQL:

```sql
SELECT replace(address, 'https://openspider.de', '') AS seite,
       unique_inlinks AS verlinkt_von,
       word_count AS woerter
FROM q_urls
WHERE is_internal = 1 AND word_count > 0
ORDER BY unique_inlinks, word_count DESC
LIMIT 5;
```

| seite | verlinkt_von | woerter |
|---|---|---|
| /en/manual/ki/ | 4 | 4582 |
| /handbuch/ki/ | 4 | 4134 |
| /en/beta/ | 9 | 1064 |
| /beta/ | 9 | 962 |
| /en/changelog/ | 11 | 6195 |

Das geht, weil ein Crawl in OpenSpider eine Datei ist. Sie endet auf `.ospider`, liegt auf deinem Rechner und ist eine gewöhnliche SQLite-Datenbank. Der Crawl von openspider.de vom 28. Dezember ist 831 KB groß. Ein Filter in einem Programm beantwortet die Fragen, an die jemand vorher gedacht hat. Für den Rest brauchst du die Daten.

## So kommst du hinein

Auf dem Mac ist `sqlite3` schon da, für Windows gibt es das Programm als kleinen Download. Öffne die Datei nur zum Lesen:

```bash
sqlite3 -readonly mein-crawl.ospider
```

Für Abfragen von außen gibt es Sichten, deren Namen mit `q_` anfangen. In `q_urls` steht eine Zeile je Adresse, in `q_links` eine je Link, mit Quelle, Ziel und Ankertext. Diese Sichten sind [dokumentiert](https://github.com/wojcikdominik/openspider/blob/main/docs/handbook/src/architecture/crawl-file.md) und bleiben stabil. In der Datei liegen auch andere Tabellen. Die gehören dem Programm und dürfen sich mit jeder Version ändern, also bau nichts darauf auf.

Welche Spalten es gibt und was sie bedeuten, sagt dir die Datei selbst, in der Sicht `q_columns`.

## Erst nachsehen, ob der Crawl fertig wurde

Bevor du jemandem erzählst, wie viele Seiten eine Website hat, frag die Datei, wie der Crawl geendet hat:

```sql
SELECT key, value
FROM q_manifest
WHERE key IN ('start_url', 'completeness', 'urls_total');
```

| key | value |
|---|---|
| start_url | https://openspider.de/ |
| completeness | complete |
| urls_total | 44 |

Bei `limited` hat ein Limit den Crawl beendet, bei `stopped` jemand von Hand. In beiden Fällen kannst du aus der Datei nicht schließen, dass es eine Seite nicht gibt. Vielleicht kam der Crawler nur nicht so weit.

## Seiten, die lange niemand angefasst hat

```sql
SELECT date(last_modified) AS stand, count(*) AS seiten
FROM q_urls
WHERE is_internal = 1 AND word_count > 0
GROUP BY stand
ORDER BY stand;
```

| stand | seiten |
|---|---|
| 2026-11-12 | 4 |
| 2026-11-20 | 8 |
| 2026-12-02 | 6 |
| 2026-12-25 | 2 |

Die vier ältesten sind Impressum und Datenschutz in zwei Sprachen. Dort ist Stillstand ein gutes Zeichen. Interessanter sind die acht vom 20. November, darunter beide Startseiten: Seitdem sind mehrere Versionen erschienen.

Die Abfrage hat eine Schwäche. Sie glaubt dem Header `Last-Modified`, und viele Systeme schicken dort die aktuelle Uhrzeit oder gar nichts. Kommt bei dir für jede Seite das heutige Datum heraus, weißt du etwas über deinen Server und nichts über deine Texte.

## Das Gewicht der Website

```sql
SELECT content_type, count(*) AS dateien, sum(transferred_bytes) AS bytes
FROM q_urls
WHERE is_internal = 1
GROUP BY content_type
ORDER BY bytes DESC;
```

| content_type | dateien | bytes |
|---|---|---|
| image/webp | 4 | 182852 |
| text/html; charset=utf-8 | 20 | 138573 |
| text/css; charset=utf-8 | 1 | 2634 |
| image/svg+xml | 1 | 651 |
| text/javascript; charset=utf-8 | 1 | 477 |

Vier Bildschirmfotos wiegen mehr als alle zwanzig Seiten zusammen, obwohl eine davon ein Changelog mit über 6.000 Wörtern ist. Wer bei uns Bytes sparen will, muss also nicht am Text kürzen. Häng `ORDER BY transferred_bytes DESC` an eine Liste der einzelnen Adressen, und du hast die Reihenfolge, in der sich das Aufräumen lohnt.

## Links, die nicht direkt ankommen

```sql
SELECT status_code, unique_inlinks AS verlinkt_von, address
FROM q_urls
WHERE status_code >= 300 OR status_code = 0;
```

| status_code | verlinkt_von | address |
|---|---|---|
| 302 | 4 | https://github.com/wojcikdominik/openspider/releases/latest |

Eine Zeile, und sie ist Absicht: Der Link führt immer zur neuesten Version. Die `0` in der Bedingung solltest du behalten. Sie steht für Adressen, von denen keine Antwort kam, und wer nur nach 404 sucht, übersieht genau die.

## Ohne OpenSpider

Du kannst die Datei auf einen Rechner legen, auf dem OpenSpider nie installiert war. Python bringt alles mit:

```python
import sqlite3

crawl = sqlite3.connect("file:mein-crawl.ospider?mode=ro", uri=True)
for (seite,) in crawl.execute(
    "SELECT address FROM q_urls WHERE length(meta_description_1) > 155"
):
    print(seite)
```

Aus fünf solchen Zeilen wird schnell eine Prüfung, die nach jedem Crawl läuft und nur etwas sagt, wenn es etwas zu sagen gibt.

Warte mit dem Kopieren, bis der Crawl beendet ist. Solange er läuft, schreibt SQLite einen Teil der Daten in eine zweite Datei daneben, und eine Kopie der Hauptdatei allein wäre unvollständig. In der fertigen Datei steht dann, was der Crawler gesehen hat. Bei einem Testsystem hinter einem Passwort solltest du dir gut überlegen, wem du sie schickst.

Die deutsche der beiden Handbuchseiten hat mit diesem Artikel übrigens [einen Link mehr](/handbuch/ki/).
