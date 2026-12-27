# Maßnahmenplan

| Angabe | Wert |
| --- | --- |
| Website | `https://www.example.com/` |
| Crawl-Datum | 2026-12-20 |
| Segment | Ganzer Crawl |
| Sprache | Deutsch |
| Modell | openai/gpt-6-luna |
| KI-Richtlinie | Nur EU |

## Kurzfazit

Zuerst die Titel: 1.237 Seiten (12,5 %) haben keinen.

*Text geprüft: Zahlen ohne Beleg im Crawl wurden entfernt.*

## Kennzahlen

| Bereich | Kennzahl | URLs | Anteil |
| --- | --- | --- | --- |
| Summary | Total URLs Crawled | 9.896 | 100 % |

| Segment | URLs | Davon indexierbar | URLs mit Issues |
| --- | --- | --- | --- |
| Shop \| \<b\>\*neu\*\</b\> | 400 | 390 | 37 |

## Maßnahmen

Dieser Plan enthält 2 von 3 gefundenen Issues.

### 1. Titel \<script\>alert(1)\</script\> ergänzen

- Priorität: Hoch
- Betroffene URLs: 1.237 (12,5 %)
- Davon indexierbar: 1.200
- Klicks: 4.500
- Issues: Page Titles: Missing; H1: Missing
- Aufwand: M

Ohne Titel fehlt \[der Text\](https\://example.org) im Suchergebnis.

Schritte:

1. Vorlage \*prüfen\*
2. 1.237 Titel schreiben

Beispieladressen:

- `https://www.example.com/a?x=1&y=%22`
- `https://www.example.org/%60fremd%60%7Cx`

*Text geprüft: Zahlen ohne Beleg im Crawl wurden entfernt.*

### 2. H1: Missing

- Priorität: Mittel
- Betroffene URLs: 12
- Davon indexierbar: 9
- Klicks: 0
- Issues: H1: Missing
- Aufwand: Nicht geschätzt

Seiten ohne H1.

Schritte:

1. H1 ergänzen.

*Text aus dem Issue-Katalog, das Modell hat hierzu keine Antwort geliefert.*

## Anhang

Die Reihenfolge der Maßnahmen berechnet OpenSpider: zuerst die Priorität, dann die Zahl der betroffenen indexierbaren URLs, dann die Kennung des Issues. Alle Zahlen stammen aus dem Crawl.

Die Zahl der betroffenen URLs ist mit den Klicks der Google Search Console gewichtet.

- Aufwand ist eine Schätzung des Modells: S bis zu einem Tag, M bis zu einer Woche, L mehr.
- Zielgruppe: Umsetzungsteam
- Modell: openai/gpt-6-luna
- Erstellt am: 2026-12-27

*KI-formuliert, Zahlen aus Crawl-Daten.*
